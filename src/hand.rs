//! Finds buttons and boxes in other programs and presses them, the way screen
//! readers do. Nothing else of what is in them is read.
use windows::core::{Interface, Result};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

pub struct Hand(IUIAutomation);
pub type Thing = IUIAutomationElement;
pub const BUTTONS: &[UIA_CONTROLTYPE_ID] = &[UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId];
pub const BOXES: &[UIA_CONTROLTYPE_ID] = &[UIA_EditControlTypeId, UIA_ComboBoxControlTypeId, UIA_DocumentControlTypeId];

impl Hand {
    pub fn new() -> Result<Self> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL).map(Self)
        }
    }
    /// Everything of these kinds in a window, with its name.
    pub fn all(&self, w: isize, kinds: &[UIA_CONTROLTYPE_ID]) -> Result<Vec<(String, Thing)>> {
        Ok(self.parts(&self.window(w)?, kinds)?.into_iter().map(|p| (p.name, p.thing)).collect())
    }
    pub fn window(&self, w: isize) -> Result<Thing> {
        unsafe { self.0.ElementFromHandle(HWND(w as _)) }
    }
    /// What is in a thing, of these kinds or of every kind.
    pub fn parts(&self, of: &Thing, kinds: &[UIA_CONTROLTYPE_ID]) -> Result<Vec<Part>> {
        unsafe {
            let conds = kinds.iter().map(|k| self.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &k.0.into()).map(Some)).collect::<Result<Vec<_>>>()?;
            let cond = if conds.is_empty() { self.0.CreateTrueCondition()? } else { self.0.CreateOrConditionFromNativeArray(&conds)? };
            // These come along, so they need no question each.
            let with = self.0.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_ControlTypePropertyId, UIA_BoundingRectanglePropertyId] {
                with.AddProperty(p)?;
            }
            let found = of.FindAllBuildCache(TreeScope_Descendants, &cond, &with)?;
            (0..found.Length()?).map(|i| {
                let e = found.GetElement(i)?;
                let r = e.CachedBoundingRectangle().unwrap_or_default();
                Ok(Part { name: e.CachedName().unwrap_or_default().to_string(), kind: e.CachedControlType().unwrap_or_default(), at: [r.left, r.top, r.right - r.left, r.bottom - r.top], thing: e })
            }).collect()
        }
    }
    /// What the keyboard types into now.
    pub fn focus(&self) -> Result<Thing> {
        unsafe { self.0.GetFocusedElement() }
    }
    /// The smallest thing around this one that also holds something whose
    /// name fits, and how many steps out it is.
    pub fn up_to(&self, e: &Thing, fits: impl Fn(&str) -> bool) -> Option<(usize, Thing)> {
        let walk = unsafe { self.0.ControlViewWalker().ok()? };
        let mut e = e.clone();
        (1..=7).find_map(|n| {
            e = unsafe { walk.GetParentElement(&e) }.ok()?;
            self.parts(&e, BUTTONS).ok()?.iter().any(|p| fits(&p.name)).then(|| (n, e.clone()))
        })
    }
}
/// Left, top, width and height are in pixels of the screen.
pub struct Part {
    pub name: String,
    pub kind: UIA_CONTROLTYPE_ID,
    pub at: [i32; 4],
    pub thing: Thing,
}
pub use windows::Win32::UI::Accessibility::{UIA_ButtonControlTypeId as BUTTON, UIA_ImageControlTypeId as IMAGE, UIA_TextControlTypeId as TEXT};
pub const ROWS: &[UIA_CONTROLTYPE_ID] = &[UIA_HyperlinkControlTypeId, UIA_ButtonControlTypeId, UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId, UIA_GroupControlTypeId];
pub fn name(e: &Thing) -> Result<String> {
    unsafe { Ok(e.CurrentName()?.to_string()) }
}
pub fn kind(e: &Thing) -> UIA_CONTROLTYPE_ID {
    unsafe { e.CurrentControlType() }.unwrap_or_default()
}
fn part<T: Interface>(e: &Thing, id: UIA_PATTERN_ID) -> Result<T> {
    unsafe { e.GetCurrentPattern(id)?.cast() }
}
/// Whether it is a switch and not a plain button.
pub fn is_switch(e: &Thing) -> bool {
    part::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId).is_ok()
}
/// The name now, and whether it is switched on, where that can be told.
pub fn state(e: &Thing) -> Result<(String, Option<bool>)> {
    unsafe {
        let on = part::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId).and_then(|p| Ok(p.CurrentToggleState()? == ToggleState_On));
        // The older way: checked, or pressed in.
        let on = on.or_else(|_| part::<IUIAutomationLegacyIAccessiblePattern>(e, UIA_LegacyIAccessiblePatternId).and_then(|p| Ok(p.CurrentState()? & 0x18 != 0)));
        Ok((e.CurrentName()?.to_string(), on.ok()))
    }
}
pub fn press(e: &Thing) -> Result<()> {
    unsafe {
        if let Ok(p) = part::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId) {
            return p.Toggle();
        }
        if let Ok(p) = part::<IUIAutomationInvokePattern>(e, UIA_InvokePatternId) {
            return p.Invoke();
        }
        part::<IUIAutomationLegacyIAccessiblePattern>(e, UIA_LegacyIAccessiblePatternId)?.DoDefaultAction()
    }
}
