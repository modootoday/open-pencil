//! Deterministic fractional sibling positions (`parentIndex.position`).
//!
//! Positions are compared as plain text by `.fig` readers. Digits are the printable ASCII
//! characters `!` (0) through `~` (93), so every generated key sorts correctly as bytes.

use crate::contract::CoreError;

const FIRST: u8 = b'!';
const LAST: u8 = b'~';
const BASE: usize = (LAST - FIRST) as usize + 1;

fn digits(label: &str, key: &str) -> Result<Vec<usize>, CoreError> {
    key.bytes()
        .map(|byte| {
            if (FIRST..=LAST).contains(&byte) {
                Ok(usize::from(byte - FIRST))
            } else {
                Err(CoreError::InvalidPatch(format!(
                    "unsupported character in {label} sibling position `{key}`"
                )))
            }
        })
        .collect()
}

fn to_char(digit: usize) -> char {
    char::from(FIRST + u8::try_from(digit).unwrap_or(0))
}

fn midpoint(lower: &[usize], upper: Option<&[usize]>) -> Vec<usize> {
    if let Some(upper) = upper {
        let mut shared = 0;
        while shared < upper.len() && lower.get(shared).copied().unwrap_or(0) == upper[shared] {
            shared += 1;
        }
        if shared > 0 {
            let mut out = upper[..shared].to_vec();
            let lower_tail = lower.get(shared..).unwrap_or(&[]);
            out.extend(midpoint(lower_tail, Some(&upper[shared..])));
            return out;
        }
    }
    let low = lower.first().copied().unwrap_or(0);
    let high = upper.and_then(|u| u.first().copied()).unwrap_or(BASE);
    if high - low > 1 {
        return vec![usize::midpoint(low, high)];
    }
    match upper {
        Some(upper) if upper.len() > 1 => vec![upper[0]],
        _ => {
            let mut out = vec![low];
            out.extend(midpoint(lower.get(1..).unwrap_or(&[]), None));
            out
        }
    }
}

/// Returns a key strictly between `lower` and `upper` (either bound may be open).
pub(super) fn between(lower: Option<&str>, upper: Option<&str>) -> Result<String, CoreError> {
    let lower_digits = lower.map(|key| digits("lower", key)).transpose()?;
    let upper_digits = upper.map(|key| digits("upper", key)).transpose()?;
    let lower_ref = lower_digits.as_deref().unwrap_or(&[]);
    if let (Some(lo), Some(hi)) = (lower, upper)
        && lo >= hi
    {
        return Err(CoreError::InvalidPatch(format!(
            "sibling positions `{lo}` and `{hi}` are not strictly ordered"
        )));
    }
    let key: String = midpoint(lower_ref, upper_digits.as_deref())
        .into_iter()
        .map(to_char)
        .collect();
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), CoreError>;

    #[test]
    fn appends_sort_after_previous_keys() -> TestResult {
        let mut keys: Vec<String> = Vec::new();
        let mut last: Option<String> = None;
        for _ in 0..200 {
            let next = between(last.as_deref(), None)?;
            if let Some(prev) = &last {
                assert!(prev < &next, "{prev} must sort before {next}");
            }
            keys.push(next.clone());
            last = Some(next);
        }
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(sorted, keys);
        Ok(())
    }

    #[test]
    fn inserts_between_neighbours_repeatedly() -> TestResult {
        let lo = "!".to_owned();
        let mut hi = "\"".to_owned();
        for _ in 0..64 {
            let mid = between(Some(&lo), Some(&hi))?;
            assert!(lo < mid && mid < hi, "{lo} < {mid} < {hi}");
            hi = mid;
        }
        let first = between(None, Some("P"))?;
        assert!(first.as_str() < "P");
        Ok(())
    }

    #[test]
    fn is_deterministic_and_rejects_bad_input() {
        assert_eq!(between(None, None).ok(), between(None, None).ok());
        assert!(between(Some("b"), Some("a")).is_err());
        assert!(between(Some("a"), Some("a")).is_err());
        assert!(between(Some("a b"), None).is_err());
    }
}
