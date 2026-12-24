# Fills in the real Windows file dialog of one process with window messages.
# It never uses keyboard focus, so it cannot type into another program.
param([int]$AppId)
$ErrorActionPreference = 'Stop'
Add-Type @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices; using System.Text;
public static class Dialogs {
  delegate bool Each(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr p, Each f, IntPtr l);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, StringBuilder l);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  static string Class(IntPtr h) { var s = new StringBuilder(64); GetClassName(h, s, 64); return s.ToString(); }
  public static IntPtr Find(int pid) {
    IntPtr found = IntPtr.Zero;
    EnumWindows((h, l) => { int p; GetWindowThreadProcessId(h, out p);
      if (p == pid && IsWindowVisible(h) && Class(h) == "#32770") { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
  public static IntPtr NameBox(IntPtr dialog) {
    IntPtr found = IntPtr.Zero;
    EnumChildWindows(dialog, (h, l) => {
      if (IsWindowVisible(h) && Class(h) == "Edit" && Class(GetParent(h)) == "ComboBox") { found = h; return false; } return true; }, IntPtr.Zero);
    return found;
  }
}
'@
$WM_SETTEXT = 0x000C; $WM_GETTEXT = 0x000D; $BM_CLICK = 0x00F5
$dialog = $box = [IntPtr]::Zero
for ($n = 0; $n -lt 50 -and $box -eq [IntPtr]::Zero; $n++) {
  Start-Sleep -Milliseconds 200
  $dialog = [Dialogs]::Find($AppId)
  if ($dialog -ne [IntPtr]::Zero) { $box = [Dialogs]::NameBox($dialog) }
}
if ($box -eq [IntPtr]::Zero) { throw 'no file dialog with a name box' }
Start-Sleep -Milliseconds 500
$text = New-Object Text.StringBuilder 512
[void][Dialogs]::SendMessage($box, $WM_GETTEXT, [IntPtr]512, $text)
'suggested name length: ' + $text.Length
[void][Dialogs]::SendMessage($box, $WM_SETTEXT, [IntPtr]::Zero, $env:VE_ANSWER)
[void][Dialogs]::PostMessage([Dialogs]::GetDlgItem($dialog, 1), $BM_CLICK, [IntPtr]::Zero, [IntPtr]::Zero)
