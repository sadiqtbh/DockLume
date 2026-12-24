//! Compatibility shim; the permanent menu bar has been removed.
use crate::gfx::Gfx;
use anyhow::Result;
pub struct MenuBar;
impl MenuBar {
    pub fn refresh(&mut self, _: &Gfx) -> Result<()> {
        Ok(())
    }
    pub fn set_visible(&mut self, _: bool) -> Result<()> {
        Ok(())
    }
    pub fn set_app_name(&mut self, _: &Gfx, _: &str) -> Result<()> {
        Ok(())
    }
}
