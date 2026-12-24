mod helpers;
mod runner;
mod threshold;

pub use runner::{compare_image_to_path, download_image, FrameRenderSettings, TestRunner};
pub use threshold::{Threshold, ThresholdSet};

/// Skips the test if the machine has no usable adapter.
///
/// Set `REND3_TEST_REQUIRE_GPU` to turn a missing adapter into a failure instead.
#[macro_export]
macro_rules! no_gpu_return {
    ($value:expr) => {
        match $value {
            Ok(value) => Ok(value),
            Err(rend3::RendererInitializationError::MissingAdapter)
                if std::env::var_os("REND3_TEST_REQUIRE_GPU").is_none() =>
            {
                eprintln!("No adapter found, skipping test");
                return Ok(());
            }
            Err(err) => Err(err),
        }
    };
}

// These always need to go last in the file, or RA gets mightily confused.
#[cfg(not(target_arch = "wasm32"))]
pub use tokio::test as test_attr;
#[cfg(target_arch = "wasm32")]
pub use wasm_bindgen_test::wasm_bindgen_test as test_attr;
