// TODO: Implement top-level window discovery and positioning.
// Planned APIs:
// - EnumWindows
// - IsWindowVisible / GetWindowLongPtrW
// - SetWindowPos
// - SetWinEventHook
//
// Filter tool windows, cloaked windows, owned popups and Zentra's own overlays.
// Do not reposition shell windows or windows that are not eligible for snapping.
