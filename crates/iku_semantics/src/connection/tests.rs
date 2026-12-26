use super::*;
use crate::field::{FieldIndexing, FieldLine, FieldValue};
use alloc::vec;
use bytes::Bytes;

fn name(text: &'static str) -> FieldName {
    FieldName::from_static(text).unwrap()
}

fn value(text: &'static str) -> FieldValue {
    FieldValue::new(Bytes::from_static(text.as_bytes())).unwrap()
}

fn section(lines: &[(&'static str, &'static str)]) -> FieldSection {
    lines
        .iter()
        .map(|&(n, v)| FieldLine::with_default_indexing(name(n), value(v)))
        .collect()
}

fn names(fields: &FieldSection) -> Vec<Vec<u8>> {
    fields
        .iter()
        .map(|line| line.name.as_bytes().to_vec())
        .collect()
}

fn names_of(expected: &[&str]) -> Vec<Vec<u8>> {
    expected.iter().map(|n| n.as_bytes().to_vec()).collect()
}

#[test]
fn is_connection_specific_is_true_for_the_six_names() {
    // RFC 9110 §7.6.1.
    for n in [
        "connection",
        "proxy-connection",
        "keep-alive",
        "te",
        "transfer-encoding",
        "upgrade",
    ] {
        assert!(is_connection_specific(&name(n)), "{n}");
    }
}

#[test]
fn is_connection_specific_is_case_insensitive_through_field_name() {
    assert!(is_connection_specific(&name("Keep-Alive")));
    assert!(is_connection_specific(&name("TRANSFER-ENCODING")));
}

#[test]
fn is_connection_specific_is_false_for_other_names() {
    for n in [
        "host",
        "content-length",
        "set-cookie",
        "x-foo",
        "connections",
        "trailer",
    ] {
        assert!(!is_connection_specific(&name(n)), "{n}");
    }
}

fn collect(fields: &FieldSection) -> Vec<Result<Token, ConnectionOptionError>> {
    options(fields).collect()
}

fn token(text: &'static str) -> Token {
    Token::from_static(text).unwrap()
}

#[test]
fn options_is_empty_without_connection_lines() {
    assert!(collect(&FieldSection::new()).is_empty());
    assert!(collect(&section(&[("host", "close")])).is_empty());
}

#[test]
fn options_reads_connection_close() {
    // RFC 9110 §7.6.1.
    assert_eq!(
        collect(&section(&[("connection", "close")])),
        vec![Ok(token("close"))]
    );
}

#[test]
fn options_reads_a_list_and_skips_empty_members() {
    let fields = section(&[("connection", "keep-alive, , upgrade,")]);
    assert_eq!(
        collect(&fields),
        vec![Ok(token("keep-alive")), Ok(token("upgrade"))]
    );
}

#[test]
fn options_reads_over_two_lines_in_order() {
    let fields = section(&[
        ("connection", "a"),
        ("host", "ignored"),
        ("Connection", "b, c"),
    ]);
    assert_eq!(
        collect(&fields),
        vec![Ok(token("a")), Ok(token("b")), Ok(token("c"))]
    );
}

#[test]
fn options_keeps_the_case_of_the_value() {
    let fields = section(&[("connection", "Close, Keep-ALIVE")]);
    let got = collect(&fields);
    assert_eq!(got[0].as_ref().unwrap().as_bytes(), b"Close");
    assert_eq!(got[1].as_ref().unwrap().as_bytes(), b"Keep-ALIVE");
    assert!(got[0].as_ref().unwrap().eq_ignore_ascii_case(b"close"));
}

#[test]
fn options_reports_a_member_that_is_not_a_token() {
    let fields = section(&[("connection", "ok, a/b")]);
    let got = collect(&fields);
    assert_eq!(got.len(), 2);
    assert_eq!(got[0], Ok(token("ok")));
    let option_error = got[1].clone().unwrap_err();
    assert_eq!((option_error.line(), option_error.member()), (0, 1));
    let error = option_error.character_error();
    assert_eq!((error.index(), error.byte()), (1, b'/'));
}

#[test]
fn options_reports_the_line_of_a_bad_member() {
    let fields = section(&[("connection", "a"), ("x", "y"), ("connection", "b, c, d/e")]);
    let got = collect(&fields);
    assert_eq!(got.len(), 4);
    let error = got[3].clone().unwrap_err();
    assert_eq!((error.line(), error.member()), (1, 2));
}

#[test]
fn options_reports_a_quoted_member() {
    let fields = section(&[("connection", "\"x\"")]);
    let got = collect(&fields);
    assert_eq!(got.len(), 1);
    let error = got[0].clone().unwrap_err().character_error();
    assert_eq!((error.index(), error.byte()), (0, b'"'));
}

#[test]
fn options_reports_a_member_with_inner_whitespace() {
    let fields = section(&[("connection", "a b")]);
    let got = collect(&fields);
    let error = got[0].clone().unwrap_err().character_error();
    assert_eq!((error.index(), error.byte()), (1, b' '));
}

#[test]
fn options_shares_the_bytes_of_the_field_value() {
    let fields = section(&[("connection", "close")]);
    let line = fields.iter().next().unwrap();
    let got = collect(&fields);
    let option = got[0].as_ref().unwrap();
    assert_eq!(option.as_bytes().as_ptr(), line.value.as_bytes().as_ptr());
}

#[test]
fn remove_connection_specific_removes_connection_and_the_fixed_five() {
    let mut fields = section(&[
        ("connection", "close"),
        ("proxy-connection", "keep-alive"),
        ("keep-alive", "timeout=5"),
        ("te", "trailers"),
        ("transfer-encoding", "chunked"),
        ("upgrade", "websocket"),
        ("host", "example.com"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["host"]));
}

#[test]
fn remove_connection_specific_removes_the_fields_connection_lists() {
    let mut fields = section(&[
        ("host", "example.com"),
        ("connection", "x-foo, x-bar"),
        ("x-foo", "1"),
        ("accept", "*/*"),
        ("x-bar", "2"),
        ("x-foo", "3"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["host", "accept"]));
}

#[test]
fn remove_connection_specific_matches_options_ignoring_case() {
    let mut fields = section(&[("Connection", "X-Foo"), ("x-foo", "1"), ("x-fooo", "2")]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["x-fooo"]));
}

#[test]
fn remove_connection_specific_reads_options_from_every_connection_line() {
    let mut fields = section(&[
        ("connection", "a"),
        ("a", "1"),
        ("b", "2"),
        ("connection", "b"),
        ("c", "3"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["c"]));
}

#[test]
fn forwarding_uses_the_header_options_again_for_trailers() {
    let mut headers = section(&[
        ("host", "example.com"),
        ("connection", "X-Hop, bad/member"),
        ("x-hop", "drop"),
        ("connection", "X-Late"),
        ("accept", "*/*"),
    ]);
    let saved: Vec<_> = options(&headers).filter_map(Result::ok).collect();
    remove_connection_specific(&mut headers);
    assert_eq!(
        headers,
        section(&[("host", "example.com"), ("accept", "*/*")])
    );

    let mut trailers = section(&[
        ("x-hop", "drop"),
        ("x-hop-extra", "first"),
        ("te", "trailers"),
    ]);
    trailers.append(FieldLine {
        name: name("x-private"),
        value: value("second"),
        indexing: FieldIndexing::Never,
    });
    trailers.extend(section(&[("x-late", "drop"), ("x-hop-extra", "third")]));
    remove_connection_specific(&mut trailers);
    trailers.retain(|line| {
        !saved
            .iter()
            .any(|option| option.eq_ignore_ascii_case(line.name.as_bytes()))
    });
    let kept: Vec<_> = trailers
        .iter()
        .map(|line| (line.name.as_bytes(), line.value.as_bytes(), line.indexing))
        .collect();
    assert_eq!(
        kept,
        [
            (&b"x-hop-extra"[..], &b"first"[..], FieldIndexing::Allow),
            (b"x-private", b"second", FieldIndexing::Never),
            (b"x-hop-extra", b"third", FieldIndexing::Allow),
        ]
    );
}

#[test]
fn remove_connection_specific_keeps_order_of_the_rest() {
    let mut fields = section(&[
        ("z", "1"),
        ("connection", "close"),
        ("a", "2"),
        ("z", "3"),
        ("m", "4"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["z", "a", "z", "m"]));
    let values: Vec<&[u8]> = fields.iter().map(|line| line.value.as_bytes()).collect();
    assert_eq!(values, vec![&b"1"[..], b"2", b"3", b"4"]);
}

#[test]
fn remove_connection_specific_removes_nothing_for_a_non_token_member() {
    let mut fields = section(&[("connection", "\"x\""), ("x", "1"), ("y", "2")]);
    remove_connection_specific(&mut fields);
    // Only Connection itself goes.
    assert_eq!(names(&fields), names_of(&["x", "y"]));

    let mut fields = section(&[("connection", "a/b"), ("a", "1"), ("b", "2")]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["a", "b"]));
}

#[test]
fn remove_connection_specific_still_uses_the_token_members_beside_a_bad_one() {
    let mut fields = section(&[("connection", "a/b, y"), ("x", "1"), ("y", "2")]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["x"]));
}

#[test]
fn remove_connection_specific_leaves_a_section_without_connection_alone() {
    let mut fields = section(&[("host", "a"), ("x", "1")]);
    let before = fields.clone();
    remove_connection_specific(&mut fields);
    assert_eq!(fields, before);
    let mut empty: FieldSection = FieldSection::new();
    remove_connection_specific(&mut empty);
    assert!(empty.is_empty());
}

#[test]
fn connection_option_error_says_what_is_not_a_token() {
    let fields = section(&[("connection", "a/b")]);
    let error = collect(&fields)[0].clone().unwrap_err();
    assert_eq!(
        alloc::format!("{error}"),
        "connection option 0 of line 0 is not a token"
    );
    assert_eq!(
        alloc::format!("{}", error.character_error()),
        "byte 0x2f at 1 is not a tchar"
    );
}

#[test]
fn remove_connection_specific_with_many_options_and_lines() {
    // 3000 options in uppercase on one line, every seventh again in lowercase
    // on another with a member that is not a token, and 12000 other lines,
    // half of them named by an option.
    let mut first = alloc::string::String::new();
    for i in 0..3000 {
        if i > 0 {
            first.push_str(", ");
        }
        first.push_str(&alloc::format!("X-Opt-{i}"));
    }
    let mut second = alloc::string::String::from("a/b");
    for i in (0..3000).step_by(7) {
        second.push_str(&alloc::format!(", x-opt-{i}"));
    }
    let mut fields = FieldSection::new();
    fields.append(FieldLine::with_default_indexing(
        FieldName::CONNECTION,
        FieldValue::new(Bytes::from(first)).unwrap(),
    ));
    let field = |text: alloc::string::String| FieldName::new(Bytes::from(text)).unwrap();
    for i in 0..6000 {
        fields.append(FieldLine::with_default_indexing(
            field(alloc::format!("x-opt-{i}")),
            value("1"),
        ));
        fields.append(FieldLine::with_default_indexing(
            field(alloc::format!("keep-{i}")),
            value("2"),
        ));
    }
    fields.append(FieldLine::with_default_indexing(
        FieldName::CONNECTION,
        FieldValue::new(Bytes::from(second)).unwrap(),
    ));
    remove_connection_specific(&mut fields);

    let mut expected = Vec::new();
    for i in 0..6000 {
        if i >= 3000 {
            expected.push(alloc::format!("x-opt-{i}").into_bytes());
        }
        expected.push(alloc::format!("keep-{i}").into_bytes());
    }
    assert_eq!(names(&fields), expected);
}

#[test]
fn remove_connection_specific_preserves_indexing_of_kept_lines() {
    let mut fields: FieldSection = [
        FieldLine {
            name: name("connection"),
            value: value("x-drop"),
            indexing: FieldIndexing::Allow,
        },
        FieldLine {
            name: name("x-never"),
            value: value("secret"),
            indexing: FieldIndexing::Never,
        },
        FieldLine {
            name: name("x-drop"),
            value: value("gone"),
            indexing: FieldIndexing::Never,
        },
        FieldLine {
            name: name("x-no-insert"),
            value: value("ephemeral"),
            indexing: FieldIndexing::NoInsert,
        },
        FieldLine {
            name: name("cookie"),
            value: value("a=1"),
            indexing: FieldIndexing::Allow,
        },
    ]
    .into_iter()
    .collect();
    remove_connection_specific(&mut fields);
    let kept: Vec<(&[u8], FieldIndexing)> = fields
        .iter()
        .map(|line| (line.name.as_bytes(), line.indexing))
        .collect();
    assert_eq!(
        kept,
        vec![
            (&b"x-never"[..], FieldIndexing::Never),
            (&b"x-no-insert"[..], FieldIndexing::NoInsert),
            (&b"cookie"[..], FieldIndexing::Allow),
        ]
    );
}

#[test]
fn remove_connection_specific_does_not_swallow_options_after_unterminated_quote() {
    let mut fields = section(&[
        ("connection", "\"bad, x-hop, x-hop-2"),
        ("x-hop", "secret"),
        ("x-hop-2", "secret2"),
        ("host", "example.com"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["host"]));
}

#[test]
fn remove_connection_specific_does_not_swallow_options_after_embedded_quote() {
    let mut fields = section(&[
        ("connection", "a\"b, x-hop"),
        ("x-hop", "secret"),
        ("host", "example.com"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["host"]));
}

#[test]
fn remove_connection_specific_does_not_swallow_options_inside_paired_quotes() {
    let mut fields = section(&[
        ("connection", "\"a, x-hop, b\", y"),
        ("x-hop", "secret"),
        ("y", "drop"),
        ("host", "example.com"),
    ]);
    remove_connection_specific(&mut fields);
    assert_eq!(names(&fields), names_of(&["host"]));

    // A trailing quote makes `x-hop"` a non-token member, so it does not strip
    // `x-hop`, while `y` after the comma is still stripped.
    let mut trailing = section(&[
        ("connection", "\"a, x-hop\", y"),
        ("x-hop", "secret"),
        ("y", "drop"),
        ("host", "example.com"),
    ]);
    remove_connection_specific(&mut trailing);
    assert_eq!(names(&trailing), names_of(&["x-hop", "host"]));
}

#[test]
fn options_counts_line_and_member_indices_across_quotes_and_empty_members() {
    let fields = section(&[
        ("connection", "\"bad, \tx-hop\t , , a\"b"),
        ("host", "example.com"),
        ("connection", "\"a, x-hop\", y"),
    ]);
    let got = collect(&fields);
    assert_eq!(got.len(), 6);

    let err0 = got[0].clone().unwrap_err();
    assert_eq!((err0.line(), err0.member()), (0, 0));
    assert_eq!(
        (
            err0.character_error().index(),
            err0.character_error().byte()
        ),
        (0, b'"')
    );

    assert_eq!(got[1], Ok(token("x-hop")));

    let err2 = got[2].clone().unwrap_err();
    assert_eq!((err2.line(), err2.member()), (0, 2));
    assert_eq!(
        (
            err2.character_error().index(),
            err2.character_error().byte()
        ),
        (1, b'"')
    );

    let err3 = got[3].clone().unwrap_err();
    assert_eq!((err3.line(), err3.member()), (1, 0));
    assert_eq!(
        (
            err3.character_error().index(),
            err3.character_error().byte()
        ),
        (0, b'"')
    );

    let err4 = got[4].clone().unwrap_err();
    assert_eq!((err4.line(), err4.member()), (1, 1));
    assert_eq!(
        (
            err4.character_error().index(),
            err4.character_error().byte()
        ),
        (5, b'"')
    );

    assert_eq!(got[5], Ok(token("y")));
}
