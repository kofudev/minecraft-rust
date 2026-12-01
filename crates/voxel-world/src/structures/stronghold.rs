use super::piece::*;
#[derive(Default)]
pub struct Rings {}
impl Rings { pub fn near(&mut self, _e: &dyn Env, _cx: i32, _cz: i32, _r: i32) -> Vec<(i32, i32)> { Vec::new() } }
pub fn build(_env: &dyn Env, _cx: i32, _cz: i32) -> Blueprint { Blueprint::default() }
