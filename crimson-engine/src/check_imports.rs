// Quick test to check imports
use object::{File, Object};
use std::path::Path;

fn main() {
    let path = Path::new(r"C:\Users\elmar\Downloads\GTA6.Xbox.v1.0.2.1-CYBERLEEK\game_scarlett_master.exe");
    
    let data = std::fs::read(path).unwrap();
    println!("File size: {} bytes", data.len());
    
    let file = File::parse(&*data).unwrap();
    println!("Format: {:?}", file.format());
    println!("Is 64-bit: {}", file.is_64());
    println!("Architecture: {:?}", file.architecture());
    
    // Check imports
    let imports = file.imports().unwrap();
    println!("\n=== IMPORTS ===");
    for import in imports {
        let dll = String::from_utf8_lossy(import.library());
        println!("DLL: {}", dll);
        let name = String::from_utf8_lossy(import.name());
        println!("  -> {}", name);
    }
}
