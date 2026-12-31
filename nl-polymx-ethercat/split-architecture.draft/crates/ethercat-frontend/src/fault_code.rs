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
    fn every_code_of_32_bits_is_read_as_it_is() {
        for code in [1, i32::MAX as u32, 1 << 31, u32::MAX] {
            assert_eq!(fault_code(Value::Integer(code.into())), Some(code));
        }
    }

    #[test]
    fn a_part_that_reads_none_or_0_tells_no_code() {
        assert_eq!(fault_code(Value::Float(None)), None);
        assert_eq!(fault_code(Value::Integer(0)), None);
    }

    #[test]
    fn a_number_no_code_can_be_is_none() {
        for number in [-1, i64::from(u32::MAX) + 1] {
            assert_eq!(fault_code(Value::Integer(number)), None, "{number}");
        }
    }
}
