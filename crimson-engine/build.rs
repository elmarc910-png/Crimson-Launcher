// build.rs - Embed crimson.ico as application icon
// This runs at compile time to embed the icon into the binary

use std::path::Path;

fn main() {
    // Tell cargo to re-run if the icon file changes
    println!("cargo:rerun-if-changed=../Crimson.ico");

    // Only run winres on Windows
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        // Use absolute path to ensure it works
        let icon_path = Path::new(r"C:\Users\elmar\Desktop\AMD-VI-Launcher\Crimson.ico");

        if icon_path.exists() {
            res.set_icon(icon_path.to_str().unwrap());
            println!("cargo:warning=Embedding icon: {}", icon_path.display());
        } else {
            println!("cargo:warning=Icon file not found at: {}", icon_path.display());
        }

        // Set application manifest for proper DPI awareness
        res.set_manifest(r#"
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="1.0.0.0" name="CrimsonLauncher" type="win32" />
  <description>Crimson Launcher - GTA 6 Xbox (AMD RDNA Edition)</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*" />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/PM</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#);

        // Set version info
        res.set("FileDescription", "Crimson Launcher - GTA 6 Xbox (AMD RDNA Edition)");
        res.set("ProductName", "Crimson Launcher");
        res.set("CompanyName", "Crimson Engine");
        res.set("LegalCopyright", "Copyright (C) 2025");
        res.set("OriginalFilename", "crimson-launcher.exe");
        res.set("InternalName", "CrimsonLauncher");

        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to compile resources: {}", e);
        }
    }
}