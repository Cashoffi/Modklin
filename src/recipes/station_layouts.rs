use crate::recipe_ir::{Ingredient, UniversalRecipe};
use serde::Deserialize;
use std::sync::LazyLock;
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
pub enum Role {
    Input,
    Output,
    Fuel,
    Catalyst,
}
#[derive(Clone, Copy, Debug, Deserialize)]
pub enum Decoration {
    Arrow,
    Fire,
    Tank,
    Shapeless,
}
#[derive(Clone, Deserialize)]
pub struct StationLayout {
    types: Vec<String>,
    pub slots: Vec<(Role, usize, usize)>,
    pub decorations: Vec<(Decoration, usize, usize)>,
}
static LAYOUTS: LazyLock<Vec<StationLayout>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("station_layouts.json")).expect("station layouts")
});
impl StationLayout {
    pub fn resolve(r: &UniversalRecipe) -> Self {
        if let Some(layout) = LAYOUTS.iter().find(|l| l.types.contains(&r.recipe_type))
            && r.inputs.len() <= layout.slots.iter().filter(|s| s.0 == Role::Input).count()
            && r.outputs.len() <= 1
        {
            let mut layout = layout.clone();
            layout.bind(r);
            return layout;
        }
        let mut layout = Self {
            types: vec![],
            slots: vec![],
            decorations: vec![(Decoration::Arrow, 4, 0)],
        };
        for (role, n, x) in [
            (Role::Input, r.inputs.len(), 0),
            (Role::Output, r.outputs.len(), 6),
        ] {
            for i in 0..n {
                layout.slots.push((role, x + i % 3, i / 3))
            }
        }
        layout.bind(r);
        layout
    }
    fn bind(&mut self, r: &UniversalRecipe) {
        let mut index = 0;
        for (role, x, y) in &mut self.slots {
            if *role != Role::Input {
                continue;
            }
            if let Some(s) = r.inputs.get(index) {
                if matches!(s.value, Ingredient::Catalyst(_)) {
                    *role = Role::Catalyst
                }
                if matches!(s.value, Ingredient::Fluid(_)) {
                    self.decorations.push((Decoration::Tank, *x, *y))
                }
            }
            index += 1;
        }
    }
}
