//! The schema-only check for migrations (design D6).
//!
//! A small lexer that understands comments, quoted identifiers, string
//! literals and dollar quotes splits a migration into statements and refuses:
//! data changes at the top level (also inside `WITH`), dollar-quoted code
//! outside a function or procedure definition, references to another
//! module's or the core's schema (except the isolation helpers), row-level
//! security and policy statements, and — also inside function bodies —
//! everything that could change a setting and so move a transaction into
//! another household.

/// Statement kinds refused at the top level of a migration.
const DATA_STATEMENTS: &[&str] = &[
    "insert", "update", "delete", "merge", "copy", "do", "truncate",
];

/// Data-modifying statements refused inside a top-level `WITH`.
const DML: &[&str] = &["insert", "update", "delete", "merge"];

/// The core helpers a migration may call.
const CORE_HELPERS: &[&str] = &[
    "enable_tenant_isolation",
    "enable_instance_scope",
    "current_household",
    "in_instance_scope",
];

/// Built-ins that run a query given as text.
const QUERY_RUNNERS: &[&str] = &[
    "query_to_xml",
    "query_to_xmlschema",
    "query_to_xml_and_xmlschema",
    "cursor_to_xml",
    "cursor_to_xmlschema",
];

/// Keywords after which a PL/pgSQL statement starts.
const BODY_STATEMENT_STARTS: &[&str] = &["begin", "then", "else", "loop"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    /// An unquoted identifier or keyword, lowercased; also numbers.
    Word(String),
    /// A `"quoted"` identifier, case kept.
    Quoted(String),
    /// The contents of a string literal.
    Str(String),
    /// The contents of a dollar-quoted string.
    Dollar(String),
    /// Any other character.
    Punct(char),
}

impl Token {
    fn word(&self) -> Option<&str> {
        match self {
            Self::Word(w) => Some(w),
            _ => None,
        }
    }

    /// The name, for identifiers.
    fn ident(&self) -> Option<&str> {
        match self {
            Self::Word(w) | Self::Quoted(w) => Some(w),
            _ => None,
        }
    }

    fn is_word(&self, word: &str) -> bool {
        self.word() == Some(word)
    }
}

/// Checks that `sql`, a migration into `schema`, changes schema only.
/// The error names the statement kind or construct that is refused.
pub(super) fn check(schema: &str, sql: &str) -> Result<(), String> {
    for statement in tokenize(sql)?.split(|t| *t == Token::Punct(';')) {
        check_statement(schema, statement)?;
    }
    Ok(())
}

fn check_statement(schema: &str, tokens: &[Token]) -> Result<(), String> {
    let words: Vec<&str> = tokens.iter().filter_map(Token::word).collect();
    let Some(&first) = words.first() else {
        return Ok(());
    };
    if DATA_STATEMENTS.contains(&first) {
        return Err(format!("{} statement", first.to_uppercase()));
    }
    if first == "set" || first == "reset" || first == "execute" {
        return Err(format!("{} statement", first.to_uppercase()));
    }
    if first == "with"
        && let Some(dml) = words.iter().find(|w| DML.contains(w))
    {
        return Err(format!(
            "data-modifying WITH clause ({})",
            dml.to_uppercase()
        ));
    }
    let routine = matches!(
        words.as_slice(),
        ["create", "function" | "procedure", ..]
            | ["create", "or", "replace", "function" | "procedure", ..]
    );
    let routine_alter = matches!(words.as_slice(), ["alter", "function" | "procedure", ..]);
    if (routine || routine_alter) && words.contains(&"set") {
        return Err("SET clause on a function or procedure".into());
    }
    if matches!(
        words.as_slice(),
        ["alter", "role" | "user" | "database", ..]
    ) && words.iter().any(|w| *w == "set" || *w == "reset")
    {
        return Err("ALTER ROLE or DATABASE … SET or RESET".into());
    }
    for token in tokens {
        match token {
            Token::Dollar(_) if !routine => {
                return Err("dollar-quoted code outside a function or procedure definition".into());
            }
            Token::Dollar(body) | Token::Str(body) if routine => check_body(schema, body)?,
            _ => {}
        }
    }
    check_constructs(schema, tokens)
}

/// Checks a function or procedure body: DML is allowed, anything that runs
/// dynamic SQL or changes a setting is not.
fn check_body(schema: &str, body: &str) -> Result<(), String> {
    let tokens = tokenize(body)?;
    for (i, token) in tokens.iter().enumerate() {
        if token.is_word("execute") {
            return Err("EXECUTE in a function body".into());
        }
        if token.is_word("set") {
            let starts_statement = match i.checked_sub(1).map(|p| &tokens[p]) {
                None | Some(Token::Punct(';')) => true,
                Some(Token::Word(w)) => BODY_STATEMENT_STARTS.contains(&w.as_str()),
                _ => false,
            };
            if starts_statement {
                return Err("SET statement in a function body".into());
            }
        }
        if let Token::Dollar(inner) = token {
            check_body(schema, inner)?;
        }
    }
    check_constructs(schema, &tokens)
}

/// Checks for constructs refused everywhere, including function bodies.
fn check_constructs(schema: &str, tokens: &[Token]) -> Result<(), String> {
    for (i, token) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1);
        let previous = i.checked_sub(1).map(|p| &tokens[p]);
        if let Some(word) = token.word() {
            if word == "set_config" || word == "reset" {
                return Err(word.to_owned());
            }
            if QUERY_RUNNERS.contains(&word) || word.starts_with("dblink") {
                return Err(format!("{word}, which runs a query given as text"));
            }
            if word == "security" && next.is_some_and(|n| n.is_word("definer")) {
                return Err("SECURITY DEFINER".into());
            }
            if word == "language" {
                let language = next.and_then(|n| match n {
                    Token::Word(w) | Token::Quoted(w) | Token::Str(w) => Some(w.to_lowercase()),
                    _ => None,
                });
                if let Some(language) = language.filter(|l| l != "sql" && l != "plpgsql") {
                    return Err(format!("LANGUAGE {language}"));
                }
            }
            if word == "row"
                && next.is_some_and(|n| n.is_word("level"))
                && tokens.get(i + 2).is_some_and(|n| n.is_word("security"))
            {
                return Err("ROW LEVEL SECURITY statement".into());
            }
            if word == "policy"
                && previous
                    .is_some_and(|p| ["create", "alter", "drop"].iter().any(|k| p.is_word(k)))
            {
                return Err("POLICY statement".into());
            }
        }
        if let (Some(qualifier), Some(Token::Punct('.'))) = (token.ident(), next) {
            let name = tokens.get(i + 2).and_then(Token::ident).unwrap_or_default();
            check_qualifier(schema, qualifier, name)?;
        }
    }
    Ok(())
}

/// Refuses a name qualified with a schema other than the migration's own,
/// except the core helpers and `pg_catalog`. Other qualifiers (table
/// aliases, `NEW.column`) are not schemas: the startup invariants allow
/// relations only in `core` and `m_*`.
fn check_qualifier(schema: &str, qualifier: &str, name: &str) -> Result<(), String> {
    let allowed = qualifier == schema
        || qualifier == "pg_catalog"
        || (qualifier == "core" && CORE_HELPERS.contains(&name));
    let foreign = qualifier == "core"
        || qualifier == "public"
        || qualifier == "information_schema"
        || qualifier.starts_with("m_")
        || qualifier.starts_with("pg_");
    if foreign && !allowed {
        return Err(format!("reference to schema `{qualifier}`"));
    }
    Ok(())
}

/// Splits SQL into tokens, dropping whitespace and comments.
fn tokenize(sql: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '-' && next == Some('-') {
            while chars.get(i).is_some_and(|&c| c != '\n') {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            i = skip_block_comment(&chars, i)?;
        } else if c == '\'' {
            let (text, end) = string_literal(&chars, i + 1, false)?;
            tokens.push(Token::Str(text));
            i = end;
        } else if c == '"' {
            let (text, end) = quoted(&chars, i + 1, '"')?;
            tokens.push(Token::Quoted(text));
            i = end;
        } else if c == '$' {
            if let Some((body, end)) = dollar_quoted(&chars, i)? {
                tokens.push(Token::Dollar(body));
                i = end;
            } else {
                tokens.push(Token::Punct('$'));
                i += 1;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while chars
                .get(i)
                .is_some_and(|&c| c.is_alphanumeric() || c == '_' || c == '$')
            {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect::<String>().to_lowercase();
            // E'…' is a string with backslash escapes.
            if word == "e" && chars.get(i) == Some(&'\'') {
                let (text, end) = string_literal(&chars, i + 1, true)?;
                tokens.push(Token::Str(text));
                i = end;
            } else {
                tokens.push(Token::Word(word));
            }
        } else {
            tokens.push(Token::Punct(c));
            i += 1;
        }
    }
    Ok(tokens)
}

/// Skips a (nestable) block comment starting at `start`; returns the index
/// after it.
fn skip_block_comment(chars: &[char], start: usize) -> Result<usize, String> {
    let mut depth = 0;
    let mut i = start;
    while i < chars.len() {
        match (chars[i], chars.get(i + 1)) {
            ('/', Some('*')) => {
                depth += 1;
                i += 2;
            }
            ('*', Some('/')) => {
                depth -= 1;
                i += 2;
                if depth == 0 {
                    return Ok(i);
                }
            }
            _ => i += 1,
        }
    }
    Err("unterminated block comment".into())
}

/// Reads a `'…'` literal whose opening quote precedes `start`; `''` is a
/// quote, and with `escapes` a backslash escapes the next character.
fn string_literal(chars: &[char], start: usize, escapes: bool) -> Result<(String, usize), String> {
    let mut text = String::new();
    let mut i = start;
    while let Some(&c) = chars.get(i) {
        if escapes && c == '\\' {
            text.extend(chars.get(i + 1));
            i += 2;
        } else if c == '\'' {
            if chars.get(i + 1) == Some(&'\'') {
                text.push('\'');
                i += 2;
            } else {
                return Ok((text, i + 1));
            }
        } else {
            text.push(c);
            i += 1;
        }
    }
    Err("unterminated string literal".into())
}

/// Reads up to the closing `quote` (doubled to escape it).
fn quoted(chars: &[char], start: usize, quote: char) -> Result<(String, usize), String> {
    let mut text = String::new();
    let mut i = start;
    while let Some(&c) = chars.get(i) {
        if c == quote {
            if chars.get(i + 1) == Some(&quote) {
                text.push(quote);
                i += 2;
                continue;
            }
            return Ok((text, i + 1));
        }
        text.push(c);
        i += 1;
    }
    Err("unterminated quoted identifier".into())
}

/// Reads a `$tag$…$tag$` string starting at `start`, or `None` when the `$`
/// does not open one (such as a `$1` parameter).
fn dollar_quoted(chars: &[char], start: usize) -> Result<Option<(String, usize)>, String> {
    let mut i = start + 1;
    while chars
        .get(i)
        .is_some_and(|&c| c.is_alphanumeric() || c == '_')
    {
        i += 1;
    }
    let tag_is_valid = chars.get(start + 1).is_none_or(|c| !c.is_ascii_digit());
    if chars.get(i) != Some(&'$') || !tag_is_valid {
        return Ok(None);
    }
    let delimiter = &chars[start..=i];
    let body_start = i + 1;
    let mut j = body_start;
    while j + delimiter.len() <= chars.len() {
        if chars[j..j + delimiter.len()] == *delimiter {
            let body = chars[body_start..j].iter().collect();
            return Ok(Some((body, j + delimiter.len())));
        }
        j += 1;
    }
    Err("unterminated dollar-quoted string".into())
}
