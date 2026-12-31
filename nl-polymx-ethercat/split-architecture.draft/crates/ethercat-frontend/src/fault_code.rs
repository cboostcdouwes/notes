use ethercat_port::Value;

/// The fault code an axis's part [`ethercat_port::axis_part::FAULT_CODE`] reads; `None` while the
/// axis reports none.
pub fn fault_code(read: Value) -> Option<u32> {
    let code = u32::try_from(read.integer().ok()?).ok()?;
    (code != 0).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_a_number_of_32_bits_that_is_not_0() {
        let integer = Value::Integer;
        for (read, code) in [
            (integer(1), Some(1)),
            (integer(1 << 31), Some(1 << 31)),
            (integer(u32::MAX.into()), Some(u32::MAX)),
            (integer(0), None),
            (integer(-1), None),
            (integer(i64::from(u32::MAX) + 1), None),
            (Value::Float(None), None),
        ] {
            assert_eq!(fault_code(read), code, "{read:?}");
        }
    }
}
