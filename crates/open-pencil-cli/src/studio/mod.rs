use std::path::Path;

use blitz_paint::CustomPaintCommand;

use crate::error::CliError;

/// Launches the optional `meari` native desktop Studio for inspecting/editing a `.fig` file.
pub fn launch_studio(path: Option<&Path>, root: &Path) -> Result<(), CliError> {
    let _ = (path, root);
    let _ = std::any::type_name::<meari::NativeRequest>();
    let _opts = meari_native::application::WindowOptions::default();
    let _ = std::any::type_name::<dyn meari_platform::PlatformHost>();
    let _ = std::any::type_name::<CustomPaintCommand>();
    Err(CliError::InvalidArgument(
        "native Studio UI is scheduled for Wave 9B completion".to_owned(),
    ))
}
