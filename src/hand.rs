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
    /// A number that is another one as soon as any name or switch in it is. One
    /// question only, so it can be asked often.
    pub fn sign(&self, of: &Thing) -> Result<u64> {
        use std::hash::{Hash, Hasher};
        unsafe {
            let with = self.0.CreateCacheRequest()?;
            for p in [UIA_NamePropertyId, UIA_ToggleToggleStatePropertyId] {
                with.AddProperty(p)?;
            }
            // The things themselves are not wanted.
            with.SetAutomationElementMode(AutomationElementMode_None)?;
            let found = of.FindAllBuildCache(TreeScope_Descendants, &self.0.CreateTrueCondition()?, &with)?;
            let mut h = std::hash::DefaultHasher::new();
            for i in 0..found.Length()? {
                let e = found.GetElement(i)?;
                e.CachedName().unwrap_or_default().to_vec().hash(&mut h);
                e.GetCachedPropertyValue(UIA_ToggleToggleStatePropertyId).ok().and_then(|v| i32::try_from(&v).ok()).hash(&mut h);
            }
            Ok(h.finish())
        }
    }
    /// The thing that this one is a part of.
    pub fn around(&self, e: &Thing) -> Option<Thing> {
        unsafe { self.0.ControlViewWalker().ok()?.GetParentElement(e).ok() }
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
/// The name, the kind and the place of a part, without the thing itself.
pub type Seen = (String, UIA_CONTROLTYPE_ID, [i32; 4]);
pub fn seen(v: &[Part]) -> Vec<Seen> {
    v.iter().map(|p| (p.name.clone(), p.kind, p.at)).collect()
}
/// Left, top, width and height are in pixels of the screen.
pub struct Part {
    pub name: String,
    pub kind: UIA_CONTROLTYPE_ID,
    pub at: [i32; 4],
    pub thing: Thing,
}
pub use windows::Win32::UI::Accessibility::{UIA_ButtonControlTypeId as BUTTON, UIA_ImageControlTypeId as IMAGE, UIA_TextControlTypeId as TEXT, UIA_HyperlinkControlTypeId as LINK, UIA_ListItemControlTypeId as ROW, UIA_TreeItemControlTypeId as LEAF, UIA_DataItemControlTypeId as LINE};
pub const ROWS: &[UIA_CONTROLTYPE_ID] = &[UIA_HyperlinkControlTypeId, UIA_ButtonControlTypeId, UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId, UIA_GroupControlTypeId];
pub fn name(e: &Thing) -> Result<String> {
    unsafe { Ok(e.CurrentName()?.to_string()) }
}
/// What a box says it is for, as its name or, when it has none, as its hint.
pub fn label(e: &Thing) -> String {
    let n = name(e).unwrap_or_default();
    if n.trim().is_empty() { unsafe { e.CurrentHelpText() }.map(|s| s.to_string()).unwrap_or_default() } else { n }
}
/// What its makers call it, which is the same in every language.
pub fn id(e: &Thing) -> String {
    unsafe { e.CurrentAutomationId() }.map(|s| s.to_string()).unwrap_or_default()
}
/// What is written in a box; none when it does not say.
pub fn value(e: &Thing) -> Option<String> {
    unsafe { part::<IUIAutomationValuePattern>(e, UIA_ValuePatternId).ok()?.CurrentValue().ok().map(|s| s.to_string()) }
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
