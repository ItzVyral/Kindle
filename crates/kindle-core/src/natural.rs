//! Tri « naturel » des noms de fichiers, comme l'Explorateur Windows :
//! `img2.jpg` avant `img10.jpg`, sans tenir compte de la casse.

use std::cmp::Ordering;

pub fn compare(a: &str, b: &str) -> Ordering {
    let mut ai = a.chars().peekable();
    let mut bi = b.chars().peekable();
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na = take_number(&mut ai);
                let nb = take_number(&mut bi);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(ca), Some(cb)) => {
                let la = ca.to_lowercase().next().unwrap_or(ca);
                let lb = cb.to_lowercase().next().unwrap_or(cb);
                if la != lb {
                    return la.cmp(&lb);
                }
                ai.next();
                bi.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied() {
        if c.is_ascii_digit() {
            s.push(c);
            it.next();
        } else {
            break;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::compare;
    use std::cmp::Ordering::*;

    #[test]
    fn numbers_are_compared_by_value() {
        assert_eq!(compare("img2.jpg", "img10.jpg"), Less);
        assert_eq!(compare("img10.jpg", "img2.jpg"), Greater);
        assert_eq!(compare("img002.jpg", "img10.jpg"), Less);
    }

    #[test]
    fn case_insensitive() {
        assert_eq!(compare("Alpha.png", "beta.png"), Less);
        assert_eq!(compare("beta.png", "Alpha.png"), Greater);
    }

    #[test]
    fn sorts_a_list() {
        let mut v = vec!["10.jpg", "1.jpg", "b.jpg", "2.jpg", "A.jpg"];
        v.sort_by(|a, b| compare(a, b));
        assert_eq!(v, ["1.jpg", "2.jpg", "10.jpg", "A.jpg", "b.jpg"]);
    }
}
