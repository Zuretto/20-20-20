//! "Is someone sitting in front of the laptop?" — answered by briefly turning on
//! the camera and running Apple's Vision face detector on the frames.
//!
//! Frames are never written to disk; each one is analysed in memory and dropped.

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureOutput, AVCaptureSession, AVCaptureSessionPreset640x480, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_media::CMSampleBuffer;
use objc2_foundation::{NSArray, NSDictionary};
use objc2_vision::{VNDetectFaceRectanglesRequest, VNImageRequestHandler, VNRequest};

/// Faces narrower than this fraction of the frame width are ignored, so a
/// colleague walking past in the background doesn't count as "you".
const MIN_FACE_WIDTH: f64 = 0.08;

/// Result of a presence check.
#[derive(Debug, Clone, Copy)]
pub struct Presence {
    pub present: bool,
    /// How many frames were analysed before deciding.
    pub frames: u32,
}

/// Turns the camera on for at most `timeout` and reports whether a face was seen.
///
/// Returns as soon as the first face is detected. Scanning several frames
/// (instead of grabbing one picture) matters: the first frames after the
/// camera starts are often dark while auto-exposure settles.
pub fn detect(timeout: Duration) -> Result<Presence> {
    ensure_camera_access()?;

    let media_type = unsafe { AVMediaTypeVideo }.context("AVMediaTypeVideo is unavailable")?;
    let device = unsafe { AVCaptureDevice::defaultDeviceWithMediaType(media_type) }
        .context("no camera found")?;
    let input = unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) }
        .map_err(|e| anyhow!("cannot open camera: {}", e.localizedDescription()))?;

    let session = unsafe { AVCaptureSession::new() };
    unsafe {
        if session.canSetSessionPreset(AVCaptureSessionPreset640x480) {
            session.setSessionPreset(AVCaptureSessionPreset640x480);
        }
        if !session.canAddInput(&input) {
            bail!("camera input cannot be added to the capture session");
        }
        session.addInput(&input);
    }

    let (tx, rx) = mpsc::sync_channel(8);
    let delegate = FrameDelegate::new(tx);
    let queue = DispatchQueue::new("twenty-twenty-twenty.camera", None);
    let output = unsafe { AVCaptureVideoDataOutput::new() };
    unsafe {
        output.setAlwaysDiscardsLateVideoFrames(true);
        output.setSampleBufferDelegate_queue(
            Some(ProtocolObject::from_ref(&*delegate)),
            Some(&queue),
        );
        if !session.canAddOutput(&output) {
            bail!("video output cannot be added to the capture session");
        }
        session.addOutput(&output);
        session.startRunning();
    }

    let result = wait_for_face(&rx, timeout);

    unsafe {
        session.stopRunning();
        output.setSampleBufferDelegate_queue(None, None);
    }

    let presence = result?;
    if presence.frames == 0 && !presence.present {
        bail!("camera delivered no frames (is it in use or the lid closed?)");
    }
    Ok(presence)
}

fn wait_for_face(rx: &Receiver<bool>, timeout: Duration) -> Result<Presence> {
    let deadline = Instant::now() + timeout;
    let mut frames = 0;
    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(remaining) {
            Ok(face) => {
                frames += 1;
                if face {
                    return Ok(Presence { present: true, frames });
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => break,
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("camera stopped unexpectedly"),
        }
    }
    Ok(Presence { present: false, frames })
}

/// Makes sure we may use the camera, prompting the user the first time.
pub fn ensure_camera_access() -> Result<()> {
    let media_type = unsafe { AVMediaTypeVideo }.context("AVMediaTypeVideo is unavailable")?;
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(media_type) };

    let granted = match status {
        AVAuthorizationStatus::Authorized => true,
        AVAuthorizationStatus::NotDetermined => {
            let (tx, rx) = mpsc::channel();
            let handler = RcBlock::new(move |granted: Bool| {
                let _ = tx.send(granted.as_bool());
            });
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(media_type, &handler)
            };
            rx.recv().unwrap_or(false)
        }
        _ => false,
    };

    if !granted {
        bail!(
            "camera access denied. Allow it in System Settings → Privacy & Security → Camera \
             (for the terminal app you run this from, or for twenty-twenty-twenty itself)"
        );
    }
    Ok(())
}

/// Runs face detection on one camera frame.
fn frame_has_face(sample_buffer: &CMSampleBuffer) -> bool {
    autoreleasepool(|_| {
        let request = unsafe { VNDetectFaceRectanglesRequest::new() };
        let handler = unsafe {
            VNImageRequestHandler::initWithCMSampleBuffer_options(
                VNImageRequestHandler::alloc(),
                sample_buffer,
                &NSDictionary::new(),
            )
        };
        let as_request: &VNRequest = &request;
        if handler
            .performRequests_error(&NSArray::from_slice(&[as_request]))
            .is_err()
        {
            return false;
        }
        unsafe { request.results() }.is_some_and(|faces| {
            faces
                .iter()
                .any(|face| unsafe { face.boundingBox() }.size.width >= MIN_FACE_WIDTH)
        })
    })
}

struct DelegateIvars {
    tx: SyncSender<bool>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and we don't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "TwentyTwentyTwentyFrameDelegate"]
    #[ivars = DelegateIvars]
    struct FrameDelegate;

    unsafe impl NSObjectProtocol for FrameDelegate {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameDelegate {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn capture_output(
            &self,
            _output: &AVCaptureOutput,
            sample_buffer: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            // If the receiver is gone or busy, just drop the frame.
            let _ = self.ivars().tx.try_send(frame_has_face(sample_buffer));
        }
    }
);

impl FrameDelegate {
    fn new(tx: SyncSender<bool>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(DelegateIvars { tx });
        unsafe { msg_send![super(this), init] }
    }
}
