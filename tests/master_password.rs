use super::*;

#[test]
fn new_passwords_must_be_long_enough_and_match() {
    assert!(check_new("short", "short").is_err());
    assert!(check_new("correct horse", "correct house").is_err());
    assert!(check_new("correct horse", "correct horse").is_ok());
}

mod ui {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn a_rejected_password_keeps_the_dialog_open(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::component::init(cx);
            cx.set_global(crate::settings::AppSettings::default());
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
