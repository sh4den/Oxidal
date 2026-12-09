use super::*;

#[test]
fn new_passwords_must_be_long_enough_and_match() {
    let strong = "quartz lantern orbit 47";
    assert!(check_new("short", "short").is_err());
    assert!(check_new(strong, "quartz lantern orbit 48").is_err());
    assert!(check_new(strong, strong).is_ok());
}

#[test]
fn guessable_passwords_are_refused_with_advice() {
    for weak in ["password1234", "qwertyuiopas", "oxidaloxidal"] {
        let err = check_new(weak, weak).unwrap_err();
        assert!(
            err.starts_with("This password is too easy to guess."),
            "{weak}"
        );
    }
}

mod ui {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_rejected_password_keeps_the_dialog_open(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_global(crate::config::settings::AppSettings::default());
        });
        let (form, cx) =
            cx.add_window_view(|window, cx| Form::new(Action::Set, Box::new(|_| {}), window, cx));
        form.update_in(cx, |form, window, cx| {
            form.new
                .update(cx, |input, cx| input.set_value("short", window, cx));
            form.submit(window, cx);
        });
        cx.run_until_parked();
        form.read_with(cx, |form, _| {
            assert!(form.error.is_some());
            assert!(!form.busy);
        });
    }
}
