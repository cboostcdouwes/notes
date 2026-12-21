//! Parts `dx` and `dy` use each other.

pub mod x {
    pub fn from_x() -> u32 {
        crate::y::from_y_plain()
    }
    pub fn from_x_plain() -> u32 {
        1
    }
}

pub mod y {
    pub fn from_y() -> u32 {
        crate::x::from_x_plain()
    }
    pub fn from_y_plain() -> u32 {
        2
    }
}
