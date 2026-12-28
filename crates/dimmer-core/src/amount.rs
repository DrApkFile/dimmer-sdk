//! Amounts in an asset's smallest units, carried as decimal strings so no
//! JavaScript number ever rounds them.
use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount(pub u128);

/// The largest amount Dimmer takes: 10^36 smallest units, beyond any real
/// token supply (10^18 tokens at 18 decimals). With at most
/// [`crate::limits::MAX_NOTES`] amounts, any sum of them fits in a `u128`.
pub const MAX_AMOUNT: u128 = 1_000_000_000_000_000_000_000_000_000_000_000_000;

impl Amount {
    pub fn parse(text: &str) -> Option<Self> {
        let canonical = text == "0"
            || (!text.is_empty()
                && !text.starts_with('0')
                && text.len() <= 37
                && text.bytes().all(|b| b.is_ascii_digit()));
        canonical
            .then(|| text.parse::<u128>().ok())
            .flatten()
            .filter(|&v| v <= MAX_AMOUNT)
            .map(Self)
    }
}

/// `a * b / c` computed exactly (the product may exceed `u128`), rounded
/// down or up. `None` when `c` is zero or the result does not fit.
pub fn mul_div(a: u128, b: u128, c: u128, round_up: bool) -> Option<u128> {
    if c == 0 {
        return None;
    }
    // 256-bit product as (hi, lo) from 64-bit limbs.
    let (a1, a0) = (a >> 64, a & u128::from(u64::MAX));
    let (b1, b0) = (b >> 64, b & u128::from(u64::MAX));
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;
    let mid = (p00 >> 64) + (p01 & u128::from(u64::MAX)) + (p10 & u128::from(u64::MAX));
    let lo = (p00 & u128::from(u64::MAX)) | (mid << 64);
    let hi = p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64);
    if hi >= c {
        return None;
    }
    // Long division of (hi, lo) by c, one bit at a time; hi < c keeps the
    // remainder below c, and `carry` holds the bit shifted out of it.
    let (mut rem, mut quot) = (hi, 0u128);
    for i in (0..128).rev() {
        let carry = rem >> 127;
        rem = (rem << 1) | ((lo >> i) & 1);
        quot <<= 1;
        if carry == 1 || rem >= c {
            rem = rem.wrapping_sub(c);
            quot |= 1;
        }
    }
    if round_up && rem != 0 {
        quot.checked_add(1)
    } else {
        Some(quot)
    }
}

impl Serialize for Amount {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0.to_string())
    }
}

impl<'de> Deserialize<'de> for Amount {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Self::parse(&text).ok_or_else(|| {
            de::Error::custom(
                "an amount is a decimal string of whole smallest units, like \"1500\"",
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_canonical_decimal_strings_are_amounts() {
        assert_eq!(Amount::parse("0"), Some(Amount(0)));
        assert_eq!(Amount::parse("1500"), Some(Amount(1500)));
        assert_eq!(
            Amount::parse("1000000000000000000000000000000000000"),
            Some(Amount(MAX_AMOUNT))
        );
        for bad in [
            "",
            "01",
            "-1",
            "1.5",
            "1e3",
            " 1",
            "340282366920938463463374607431768211456",
            "1000000000000000000000000000000000001",
            "99999999999999999999999999999999999999",
        ] {
            assert_eq!(Amount::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn mul_div_is_exact_where_the_product_overflows() {
        let m = u128::MAX;
        assert_eq!(mul_div(m, m, m, false), Some(m));
        assert_eq!(mul_div(m, 2, 4, false), Some(m / 2));
        assert_eq!(mul_div(m, 3, 2, false), None);
        assert_eq!(mul_div(7, 1, 0, false), None);
        assert_eq!(mul_div(10, 3, 4, false), Some(7));
        assert_eq!(mul_div(10, 3, 4, true), Some(8));
        assert_eq!(mul_div(12, 3, 4, true), Some(9));
        assert_eq!(mul_div(0, m, 1, true), Some(0));
        assert_eq!(mul_div(MAX_AMOUNT, 10_000, 10_000, false), Some(MAX_AMOUNT));
        assert_eq!(
            mul_div(MAX_AMOUNT, 9_999, 10_000, true),
            Some(MAX_AMOUNT / 10_000 * 9_999)
        );
        // Against plain arithmetic where it cannot overflow.
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        for _ in 0..2000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let (a, b, c) = (
                u128::from(x >> 1),
                u128::from(x as u32),
                u128::from((x >> 20) as u32) + 1,
            );
            assert_eq!(mul_div(a, b, c, false), Some(a * b / c));
            assert_eq!(mul_div(a, b, c, true), Some((a * b).div_ceil(c)));
        }
    }
}
