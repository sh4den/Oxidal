use super::*;

fn send(text: &str) -> Step {
    Step::Send(text.as_bytes().to_vec())
}

#[test]
fn every_line_presses_enter() {
    assert_eq!(parse_script("ls -la").unwrap(), [send("ls -la\r")]);
    assert_eq!(
        parse_script("cd /var/log\ntail -f syslog\n").unwrap(),
        [send("cd /var/log\rtail -f syslog\r")]
    );
    assert_eq!(parse_script("\n").unwrap(), [send("\r")]);
    assert_eq!(parse_script("").unwrap(), []);
}

#[test]
fn a_trailing_backslash_joins_lines_without_enter() {
    assert_eq!(parse_script("echo \\\nhi").unwrap(), [send("echo hi\r")]);
    assert_eq!(parse_script("password\\").unwrap(), [send("password")]);
}

#[test]
fn wait_only_lines_pause_without_pressing_enter() {
    assert_eq!(
        parse_script("sudo -i\n{wait 1.5s}\nwhoami").unwrap(),
        [
            send("sudo -i\r"),
            Step::Wait(Duration::from_millis(1500)),
            send("whoami\r"),
        ]
    );
    assert_eq!(
        parse_script("{wait 250ms}{wait 2}").unwrap(),
        [
            Step::Wait(Duration::from_millis(250)),
            Step::Wait(Duration::from_millis(2)),
        ]
    );
}

#[test]
fn tags_send_keys_and_control_characters() {
    assert_eq!(
        parse_script("top{wait 2s}q\\").unwrap(),
        [send("top"), Step::Wait(Duration::from_secs(2)), send("q")]
    );
    assert_eq!(
        parse_script("{ctrl+c}{Up}{enter}\\").unwrap(),
        [send("\x03"), Step::Key(Key::Up), send("\r")]
    );
    assert_eq!(parse_script("{esc}:wq").unwrap(), [send("\x1b:wq\r")]);
}

#[test]
fn escapes_cover_literal_braces_backslashes_and_raw_bytes() {
    assert_eq!(
        parse_script("echo \\{x\\} \\\\ \\t\\x41\\").unwrap(),
        [send("echo {x} \\ \tA")]
    );
}

#[test]
fn mistakes_are_reported_with_their_line() {
    assert_eq!(
        parse_script("ok\n{wait}").unwrap_err(),
        "line 2: \"{wait}\" needs a number, like {wait 500} or {wait 2s}"
    );
    assert_eq!(
        parse_script("{shout}").unwrap_err(),
        "line 1: unknown tag \"{shout}\""
    );
    assert_eq!(
        parse_script("a\nb {up").unwrap_err(),
        "line 2: \"{\" is never closed"
    );
    assert_eq!(
        parse_script("\\q").unwrap_err(),
        "line 1: unknown escape \"\\q\""
    );
    assert_eq!(
        parse_script("{wait 11m}").unwrap_err(),
        "line 1: \"{wait 11m}\" needs a number, like {wait 500} or {wait 2s}"
    );
    assert!(parse_script("{wait 700s}").is_err());
}

#[test]
fn recorded_input_formats_into_a_readable_script() {
    assert_eq!(format_bytes(b"ls -la\r"), "ls -la\n");
    assert_eq!(format_bytes(b"vim\r\x1b:q!\r"), "vim\n{esc}:q!\n");
    assert_eq!(format_bytes(b"\x1b[A\x1bOB\r"), "{up}{down}\n");
    assert_eq!(format_bytes(b"\x03"), "{ctrl+c}\\");
    assert_eq!(
        format_bytes(b"a{b}\\\x7f\t\x1b[3~"),
        "a\\{b}\\\\{backspace}{tab}{delete}\\"
    );
    assert_eq!(format_bytes("café\r".as_bytes()), "café\n");
    assert_eq!(format_bytes(b"\xff\r"), "\\xff\n");
}

#[test]
fn formatting_then_parsing_gives_back_the_same_bytes() {
    let samples: [&[u8]; 6] = [
        b"ssh admin@10.0.0.1\r",
        b"echo {braces} \\back\r\x03",
        b"\x1b[A\x1b[A\r",
        b"partial input",
        b"line\nfeed\r\r",
        "naïve \u{1F600}\r".as_bytes(),
    ];
    for bytes in samples {
        let script = format_bytes(bytes);
        let replayed: Vec<u8> = parse_script(&script)
            .unwrap()
            .into_iter()
            .flat_map(|step| match step {
                Step::Send(bytes) => bytes,
                Step::Key(key) => key.bytes(false),
                Step::Wait(_) => Vec::new(),
            })
            .collect();
        assert_eq!(replayed, bytes, "{script:?}");
    }
}

#[test]
fn cursor_keys_follow_the_terminal_mode() {
    assert_eq!(Key::Left.bytes(false), b"\x1b[D");
    assert_eq!(Key::Left.bytes(true), b"\x1bOD");
}

#[test]
fn summaries_show_one_command_or_a_line_count() {
    assert_eq!(Macro::new("a", "  uptime  \n").summary(), "uptime");
    assert_eq!(Macro::new("a", "a\n\nb\nc").summary(), "3 lines");
    assert_eq!(Macro::new("a", "\n").summary(), "Empty");
}
