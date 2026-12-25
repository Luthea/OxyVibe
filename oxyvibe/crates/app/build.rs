//! Puts the icon and the name of the app inside the program.
fn main() {
    println!("cargo:rerun-if-changed=assets/oxyvibe.ico");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/oxyvibe.ico").set("ProductName", "OxyVibe").set("FileDescription", "OxyVibe");
    r.compile().expect("icon");
}
