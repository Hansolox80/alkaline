//! Formato de texto da Valve (`libraryfolders.vdf`, `appmanifest_*.acf`).

#[derive(Debug, PartialEq)]
pub enum Vdf {
    Text(String),
    Map(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Leitura tolerante: um arquivo cortado devolve o que deu para entender.
    pub fn parse(s: &str) -> Self {
        let mut t = Tokens(s.char_indices().peekable(), s);
        Self::Map(map(&mut t, 0))
    }

    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Self::Map(m) => m.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Self::Text(_) => None,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Self::Text(t) => Some(t),
            Self::Map(_) => None,
        }
    }

    pub fn items(&self) -> &[(String, Vdf)] {
        match self {
            Self::Map(m) => m,
            Self::Text(_) => &[],
        }
    }
}

enum Token {
    Word(String),
    Open,
    Close,
}

struct Tokens<'a>(std::iter::Peekable<std::str::CharIndices<'a>>, &'a str);

impl Iterator for Tokens<'_> {
    type Item = Token;
    fn next(&mut self) -> Option<Token> {
        loop {
            let (i, c) = self.0.next()?;
            return Some(match c {
                c if c.is_whitespace() => continue,
                '{' => Token::Open,
                '}' => Token::Close,
                '/' if self.1[i..].starts_with("//") => {
                    while self.0.next_if(|(_, c)| *c != '\n').is_some() {}
                    continue;
                }
                // Condição de plataforma, como [$WIN32].
                '[' => {
                    while self.0.next_if(|(_, c)| *c != ']').is_some() {}
                    self.0.next();
                    continue;
                }
                '"' => {
                    let mut s = String::new();
                    while let Some((_, c)) = self.0.next() {
                        match c {
                            '"' => break,
                            '\\' => match self.0.next()?.1 {
                                'n' => s.push('\n'),
                                't' => s.push('\t'),
                                c => s.push(c),
                            },
                            c => s.push(c),
                        }
                    }
                    Token::Word(s)
                }
                c => {
                    let mut s = String::from(c);
                    while let Some((_, c)) =
                        self.0.next_if(|(_, c)| !c.is_whitespace() && !matches!(c, '{' | '}' | '"'))
                    {
                        s.push(c);
                    }
                    Token::Word(s)
                }
            });
        }
    }
}

fn map(t: &mut Tokens, depth: usize) -> Vec<(String, Vdf)> {
    let mut out = vec![];
    // Limite de profundidade: um arquivo malformado não pode estourar a pilha.
    while let (Some(Token::Word(k)), true) = (t.next(), depth < 32) {
        match t.next() {
            Some(Token::Word(v)) => out.push((k, Vdf::Text(v))),
            Some(Token::Open) => out.push((k, Vdf::Map(map(t, depth + 1)))),
            _ => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_bibliotecas_da_steam() {
        let v = Vdf::parse(
            r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps"
		{
			"730"		"35000000000"
		}
	}
	// comentário
	"1" { "path" "D:\\Jogos \"X\"" }
}"#,
        );
        let f = v.get("LibraryFolders").unwrap();
        assert_eq!(f.items().len(), 2);
        assert_eq!(f.get("0").unwrap().text("path"), Some(r"C:\Program Files (x86)\Steam"));
        assert_eq!(f.get("0").unwrap().get("apps").unwrap().text("730"), Some("35000000000"));
        assert_eq!(f.get("1").unwrap().text("path"), Some(r#"D:\Jogos "X""#));
    }

    #[test]
    fn arquivo_cortado_nao_trava() {
        for s in ["", "\"a", "\"a\" {", "}", "\"a\" { \"b\" \"c", "[$WIN32", "\\", "\"\\"] {
            let _ = Vdf::parse(s);
        }
        let _ = Vdf::parse(&"\"a\" {".repeat(10_000));
        assert_eq!(Vdf::parse("a { b c [$WIN32] d e }").get("a").unwrap().text("d"), Some("e"));
    }
}
