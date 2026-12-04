//! A window with what the core would show in two tool windows: a table and a form side by side.

use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, Window,
    component::{ActiveTheme as _, StyledExt as _, table::{DataTable, TableState}},
    div,
};

use crate::{form::PluginForm, table::PluginTable};

pub struct Surface {
    pub table: Entity<TableState<PluginTable>>,
    pub form: Option<Entity<PluginForm>>,
}

impl Render for Surface {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .size_full()
            .h_flex()
            .items_start()
            .bg(theme.background)
            .text_color(theme.foreground)
            .text_sm()
            .child(div().flex_1().h_full().child(DataTable::new(&self.table).stripe(true)))
            .children(self.form.clone().map(|form| {
                div().w(gpui_kit::px(380.)).h_full().p_4().border_l_1().border_color(theme.border).child(form)
            }))
    }
}
