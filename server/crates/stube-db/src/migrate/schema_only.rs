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

/// Statement kinds refused at the top level of a migration: data changes
/// (`EXPLAIN ANALYZE` runs its statement), statements that change a setting
/// or run a prepared statement, and transaction control, which would end the
/// migration's transaction.
const REFUSED_STATEMENTS: &[&str] = &[
    "insert",
    "update",
    "delete",
    "merge",
    "copy",
    "do",
    "truncate",
    "explain",
    "set",
    "reset",
    "execute",
    "prepare",
    "begin",
    "start",
    "commit",
    "end",
    "rollback",
    "abort",
    "savepoint",
    "release",
];

/// Built-in names refused everywhere: they change settings or run a query
/// given as text.
const REFUSED_NAMES: &[&str] = &[
    "set_config",
    "pg_settings",
    "query_to_xml",
    "query_to_xmlschema",
    "query_to_xml_and_xmlschema",
    "cursor_to_xml",
    "cursor_to_xmlschema",
];

/// Data-modifying statements refused inside a top-level `WITH`.
const DML: &[&str] = &["insert", "update", "delete", "merge"];

/// The core helpers a migration may call.
const CORE_HELPERS: &[&str] = &[
    "enable_tenant_isolation",
    "enable_instance_scope",
    "current_household",
    "in_instance_scope",
    // Reads the floor of the version numbers, for a column default.
    "next_version",
];

/// Keywords after which a PL/pgSQL statement starts. Any other identifier
/// before `SET` makes it part of a statement (`UPDATE t SET`, `ALTER COLUMN
/// c SET`, `DO UPDATE SET`); anything else before it (`;`, a `<<label>>`)
/// makes it a `SET` statement.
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
    if REFUSED_STATEMENTS.contains(&first) {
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
    if matches!(words.as_slice(), ["alter", "extension", ..]) {
        // Adding a table to an extension would hide it from the startup
        // invariants.
        return Err("ALTER EXTENSION statement".into());
    }
    let routine_alter = matches!(
        words.as_slice(),
        ["alter", "function" | "procedure" | "routine", ..]
    );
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
    for (i, token) in tokens.iter().enumerate() {
        let after_as = i.checked_sub(1).is_some_and(|p| tokens[p].is_word("as"));
        match token {
            Token::Dollar(_) if !routine => {
                return Err("dollar-quoted code outside a function or procedure definition".into());
            }
            // The body follows `AS`; other literals (defaults) are data.
            Token::Dollar(body) | Token::Str(body) if routine && after_as => {
                check_body(schema, body)?;
            }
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
        let previous = i.checked_sub(1).map(|p| &tokens[p]);
        let Some(word) = token.word() else {
            continue;
        };
        if word == "execute" {
            return Err("EXECUTE in a function body".into());
        }
        if word == "set" || word == "reset" {
            let starts_statement = match previous {
                Some(Token::Word(w)) => BODY_STATEMENT_STARTS.contains(&w.as_str()),
                Some(Token::Quoted(_)) => false,
                _ => true,
            };
            if starts_statement {
                return Err(format!(
                    "{} statement in a function body",
                    word.to_uppercase()
                ));
            }
        }
        let after_ddl =
            previous.is_some_and(|p| ["create", "alter", "replace"].iter().any(|k| p.is_word(k)));
        if after_ddl && ["function", "procedure", "routine"].contains(&word) {
            return Err("function definition inside a function body".into());
        }
        if previous.is_some_and(|p| p.is_word("alter"))
            && ["role", "user", "database"].contains(&word)
        {
            return Err("ALTER ROLE or DATABASE inside a function body".into());
        }
    }
    check_constructs(schema, &tokens)
}

/// Checks for constructs refused everywhere, including function bodies.
fn check_constructs(schema: &str, tokens: &[Token]) -> Result<(), String> {
    for (i, token) in tokens.iter().enumerate() {
        let next = tokens.get(i + 1);
        // Quoted names count too: `"set_config"(…)` calls the built-in.
        if let Some(name) = token.ident()
            && (REFUSED_NAMES.contains(&name) || name.starts_with("dblink"))
        {
            return Err(format!(
                "{name}, which changes settings or runs a query given as text"
            ));
        }
        if let Some(word) = token.word() {
            match word {
                "security" if next.is_some_and(|n| n.is_word("definer")) => {
                    return Err("SECURITY DEFINER".into());
                }
                "row"
                    if next.is_some_and(|n| n.is_word("level"))
                        && tokens.get(i + 2).is_some_and(|n| n.is_word("security")) =>
                {
                    return Err("ROW LEVEL SECURITY statement".into());
                }
                "policy"
                    if i.checked_sub(1).is_some_and(|p| {
                        ["create", "alter", "drop"]
                            .iter()
                            .any(|k| tokens[p].is_word(k))
                    }) =>
                {
                    return Err("POLICY statement".into());
                }
                "language" => {
                    let language = next.and_then(|n| match n {
                        Token::Word(w) | Token::Quoted(w) | Token::Str(w) => Some(w.to_lowercase()),
                        _ => None,
                    });
                    if let Some(language) = language.filter(|l| l != "sql" && l != "plpgsql") {
                        return Err(format!("LANGUAGE {language}"));
                    }
                }
                _ => {}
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
/// except the core helpers and `pg_catalog`. A lexer cannot tell a schema
/// from a table alias or `NEW.column`, so only qualifiers that can name a
/// schema are refused: `core`, `public`, `information_schema`, `m_*` and
/// `pg_*`. That is complete because the startup invariants allow relations
/// only in `core` and `m_*`.
fn check_qualifier(schema: &str, qualifier: &str, name: &str) -> Result<(), String> {
    let allowed = qualifier == schema
        || qualifier == "pg_catalog"
        || (qualifier == "core" && CORE_HELPERS.contains(&name));
    let schema_like = qualifier == "core"
        || qualifier == "public"
        || qualifier == "information_schema"
        || qualifier.starts_with("m_")
        || qualifier.starts_with("pg_");
    if schema_like && !allowed {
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
        } else if c == '\'' || c == '"' {
            let (text, end) = quoted(&chars, i + 1, c, false)?;
            tokens.push(if c == '"' {
                Token::Quoted(text)
            } else {
                Token::Str(text)
            });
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
            // U&"…" and U&'…' hide names behind escapes; refuse them.
            if word == "u" && chars.get(i) == Some(&'&') {
                return Err("Unicode escape identifier or string (U&)".into());
            }
            // E'…' is a string with backslash escapes.
            if word == "e" && chars.get(i) == Some(&'\'') {
                let (text, end) = quoted(&chars, i + 1, '\'', true)?;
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

/// Reads up to the closing `quote`, whose opening one precedes `start`. A
/// doubled quote is a quote; with `escapes` (`E'…'`), a backslash escapes
/// the next character.
fn quoted(
    chars: &[char],
    start: usize,
    quote: char,
    escapes: bool,
) -> Result<(String, usize), String> {
    let mut text = String::new();
    let mut i = start;
    while let Some(&c) = chars.get(i) {
        if escapes && c == '\\' {
            text.extend(chars.get(i + 1));
            i += 2;
        } else if c == quote {
            if chars.get(i + 1) != Some(&quote) {
                return Ok((text, i + 1));
            }
            text.push(quote);
            i += 2;
        } else {
            text.push(c);
            i += 1;
        }
    }
    Err(if quote == '"' {
        "unterminated quoted identifier".into()
    } else {
        "unterminated string literal".into()
    })
}

/// Reads a `$tag$…$tag$` string starting at `start`, or `None` when the `$`
/// does not open one (such as a `$1` parameter).
fn dollar_quoted(chars: &[char], start: usize) -> Result<Option<(String, usize)>, String> {
    if chars.get(start + 1).is_some_and(char::is_ascii_digit) {
        return Ok(None);
    }
    let mut i = start + 1;
    while chars
        .get(i)
        .is_some_and(|&c| c.is_alphanumeric() || c == '_')
    {
        i += 1;
    }
    if chars.get(i) != Some(&'$') {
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
