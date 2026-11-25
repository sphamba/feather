pub mod geometry;
pub mod stl;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}

#[cfg(test)]
mod tests {
    #[test]
    fn greet() {
        assert_eq!(super::greet("Feather"), "Hello, Feather!");
    }
}
