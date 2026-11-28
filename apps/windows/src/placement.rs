#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

impl Placement {
    pub fn parse(text: &str) -> Option<Placement> {
        let mut parts = text.split_whitespace();
        if parts.next()? != "1" {
            return None;
        }
        let mut number = || parts.next()?.parse::<i32>().ok();
        let (left, top, right, bottom) = (number()?, number()?, number()?, number()?);
        let maximized = match number()? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let width = right.checked_sub(left)?;
        let height = bottom.checked_sub(top)?;
        if !(100..=100_000).contains(&width) || !(100..=100_000).contains(&height) {
            return None;
        }
        Some(Placement {
            left,
            top,
            right,
            bottom,
            maximized,
        })
    }

    pub fn format(&self) -> String {
        format!(
            "1 {} {} {} {} {}\n",
            self.left,
            self.top,
            self.right,
            self.bottom,
            u8::from(self.maximized)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let p = Placement {
            left: -1200,
            top: 40,
            right: -200,
            bottom: 840,
            maximized: true,
        };
        assert_eq!(Placement::parse(&p.format()), Some(p));
    }

    #[test]
    fn rejects_damaged_text() {
        for bad in [
            "",
            "1",
            "2 0 0 800 600 0",
            "1 0 0 800 600 2",
            "1 0 0 50 600 0",
            "1 800 0 0 600 0",
            "1 a b c d e",
            "1 0 0 2147483647 600 0",
        ] {
            assert_eq!(Placement::parse(bad), None, "{bad}");
        }
    }
}
