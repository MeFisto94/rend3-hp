//! Helpers for working with wgpu error scopes.

use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll},
};

use wgpu::{Device, ErrorScopeGuard};

/// Helper for working with allocation failure error scopes.
///
/// Because WebGPU uses asynchronous allocation, we cannot handle allocation failures
/// on WebGPU. This will always return success on WebGPU.
#[must_use = "All error scopes must end in a call to `end`"]
pub struct AllocationErrorScope {
    /// Taken by `end`, so that the destructor knows if it was called or not.
    guard: Option<ErrorScopeGuard>,
}

impl AllocationErrorScope {
    /// Create a new AllocationErrorScope on this device.
    pub fn new(device: &Device) -> Self {
        Self { guard: Some(device.push_error_scope(wgpu::ErrorFilter::OutOfMemory)) }
    }

    pub fn end(mut self) -> Result<(), wgpu::Error> {
        // End has been called, no need to error.
        let guard = self.guard.take().unwrap();

        // The future we get from wgpu will always be immedately ready on webgl/native. We can't
        // reasonably handle failures on webgpu. As such we don't want to wait
        // for the future to complete, just manually poll it once.

        let future = pin!(guard.pop());
        match future.poll(&mut Context::from_waker(&noop_waker::noop_waker())) {
            // We got an error, so return an error.
            Poll::Ready(Some(error)) => Err(error),
            // We got no error, so return success.
            Poll::Ready(None) => Ok(()),
            // We're on webgpu, pretend everything always works.
            Poll::Pending => Ok(()),
        }
    }
}

impl Drop for AllocationErrorScope {
    fn drop(&mut self) {
        if self.guard.is_some() {
            log::error!("AllocationErrorScope dropped without calling `end`");
        }
    }
}
