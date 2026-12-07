use std::cell::Cell;

use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    form::{Field, Form},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
    Styled as _, Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _, rems,
};

use crate::timer_view::TimerView;

/// Opens the task creation dialog and focuses its name field.
pub(crate) fn open(owner: WeakEntity<TimerView>, window: &mut Window, cx: &mut App) {
    if window.has_active_dialog(cx) {
        return;
    }
    let editor = cx.new(|cx| TaskDialog::new(owner, window, cx));
    let initial_focus = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            editor
                .read(cx)
                .name
                .read(cx)
                .focus_handle(cx)
                .focus(window, cx);
        }
        dialog
            .title("Add task")
            .centered()
            .width(rems(24.).to_pixels(window.rem_size()))
            .child(editor.clone())
    });
}

struct TaskDialog {
    owner: WeakEntity<TimerView>,
    name: Entity<InputState>,
    error: Option<&'static str>,
    _subscription: Subscription,
}

impl TaskDialog {
    fn new(owner: WeakEntity<TimerView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. Draft proposal"));
        let subscription = cx.subscribe_in(&name, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.add_task(window, cx);
            }
        });
        Self {
            owner,
            name,
            error: None,
            _subscription: subscription,
        }
    }

    fn add_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value();
        match self
            .owner
            .update(cx, |view, cx| view.add_task(&name, window, cx))
        {
            Ok(Err(error)) => {
                self.error = Some(error);
                cx.notify();
            }
            Ok(Ok(())) | Err(_) => window.close_dialog(cx),
        }
    }
}

impl Render for TaskDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_4()
            .child(
                Form::new().child(
                    Field::new().label("Task name").child(
                        Input::new(&self.name)
                            .id("task-name")
                            .aria_label("Task name")
                            .w_full(),
                    ),
                ),
            )
            .when_some(self.error, |form, error| {
                form.child(div().text_sm().text_color(cx.theme().danger).child(error))
            })
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-task")
                            .outline()
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("create-task")
                            .primary()
                            .label("Add task")
                            .on_click(cx.listener(|this, _, window, cx| this.add_task(window, cx))),
                    ),
            )
    }
}
