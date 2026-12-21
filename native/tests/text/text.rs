//! Run the font parser and Unicode tests directly from the text engine.

#![cfg(test)]

#[path = "../../src/engine"]
pub mod engine {
    pub mod text {
        pub mod compose;
        pub mod digest;
        pub mod opentype;
        pub mod utf8;
    }
}
