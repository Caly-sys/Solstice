fn main() {
    // Embed the application icon into the Windows executable
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/solstice.ico");
        res.compile().expect("Failed to compile Windows resources");
    }
}
