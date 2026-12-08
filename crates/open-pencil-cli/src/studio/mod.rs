use std::path::Path;

use anyrender::Scene;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::BaseDocument;
use blitz_html::HtmlDocument;
use blitz_paint::CustomPaintCommand;

use crate::error::CliError;

/// Launches the optional `meari` native desktop Studio for inspecting/editing a `.fig` file.
pub fn launch_studio(path: Option<&Path>, root: &Path) -> Result<(), CliError> {
    let _ = (path, root);
    let _ = std::any::type_name::<meari::NativeRequest>();
    let _ = std::any::type_name::<BaseDocument>();
    let _ = std::any::type_name::<HtmlDocument>();
    let _ = std::any::type_name::<CustomPaintCommand>();
    let _ = std::any::type_name::<dyn meari_platform::PlatformHost>();
    let _ = std::any::type_name::<Scene>();
    let _ = std::any::type_name::<VelloCpuImageRenderer>();
    let _ = std::any::type_name::<softbuffer::Context<std::sync::Arc<dyn winit::window::Window>>>();
    let _ = std::any::type_name::<winit::event_loop::EventLoop>();
    Err(CliError::InvalidArgument(
        "native Studio UI is scheduled for Wave 9B completion".to_owned(),
    ))
}
