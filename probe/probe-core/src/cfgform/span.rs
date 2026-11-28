#[derive(Clone, Debug)]
pub(crate) struct Lines {
    pub l: Vec<String>,
    cr: Vec<bool>,
    nl: bool,
    map: Vec<Option<usize>>,
}

pub(crate) enum Ed {
    Rep(usize, String),
    Del(usize, usize),
    Ins(usize, Vec<String>),
}

impl Lines {
    pub fn new(t: &str) -> Lines {
        if t.is_empty() {
            return Lines { l: Vec::new(), cr: Vec::new(), nl: true, map: Vec::new() };
        }
        let nl = t.ends_with('\n');
        let body = if nl { &t[..t.len() - 1] } else { t };
        let mut l = Vec::new();
        let mut cr = Vec::new();
        for x in body.split('\n') {
            match x.strip_suffix('\r') {
                Some(y) => {
                    l.push(y.to_string());
                    cr.push(true);
                }
                None => {
                    l.push(x.to_string());
                    cr.push(false);
                }
            }
        }
        let map = (0..l.len()).map(Some).collect();
        Lines { l, cr, nl, map }
    }

    pub fn text(&self) -> String {
        let mut s = String::new();
        for (i, x) in self.l.iter().enumerate() {
            s.push_str(x);
            if self.cr[i] {
                s.push('\r');
            }
            if i + 1 < self.l.len() || self.nl {
                s.push('\n');
            }
        }
        s
    }

    pub fn lf(&self) -> String {
        let mut s = self.l.join("\n");
        if !self.l.is_empty() {
            s.push('\n');
        }
        s
    }

    pub fn at(&self, orig: usize) -> Option<usize> {
        self.map.get(orig).copied().flatten()
    }

    fn crlf(&self) -> bool {
        self.cr.iter().filter(|c| **c).count() * 2 > self.cr.len()
    }

    pub fn apply(&mut self, eds: Vec<Ed>) {
        for e in eds {
            match e {
                Ed::Rep(i, s) => self.l[i] = s,
                Ed::Del(a, b) => {
                    self.l.drain(a..b);
                    self.cr.drain(a..b);
                    for m in self.map.iter_mut() {
                        *m = match *m {
                            Some(x) if x >= a && x < b => None,
                            Some(x) if x >= b => Some(x - (b - a)),
                            o => o,
                        };
                    }
                }
                Ed::Ins(i, v) => {
                    let n = v.len();
                    let c = self.crlf();
                    let i = i.min(self.l.len());
                    if !self.nl && i == self.l.len() && i > 0 && n > 0 {
                        self.cr[i - 1] = c;
                    }
                    self.l.splice(i..i, v);
                    self.cr.splice(i..i, std::iter::repeat(c).take(n));
                    for m in self.map.iter_mut() {
                        if let Some(x) = m {
                            if *x >= i {
                                *x += n;
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn ind(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

pub(crate) fn blank(line: &str) -> bool {
    line.trim().is_empty()
}
