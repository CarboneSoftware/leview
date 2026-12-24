# A small window from which the end-to-end tests drag files, as a person does from the Explorer.
# drag-source.ps1 <left> <top> <file>...    (in real pixels)
param([int]$Left, [int]$Top, [Parameter(ValueFromRemainingArguments)][string[]]$Files)

$ErrorActionPreference = 'Stop'
Add-Type -Namespace Native -Name Dpi -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();'
$null = [Native.Dpi]::SetProcessDPIAware()
Add-Type -AssemblyName System.Windows.Forms

$list = New-Object System.Collections.Specialized.StringCollection
$list.AddRange($Files)
$data = New-Object System.Windows.Forms.DataObject
$data.SetFileDropList($list)

$form = New-Object System.Windows.Forms.Form
$form.Text = 'Leview drag source'
$form.FormBorderStyle = 'None'
$form.StartPosition = 'Manual'
$form.Bounds = New-Object System.Drawing.Rectangle $Left, $Top, 60, 60
$form.BackColor = 'Orange'
$form.TopMost = $true
$form.ShowInTaskbar = $false
$form.add_MouseDown({
    $null = $form.DoDragDrop($data, 'Copy')
    $form.Close()
})
$null = $form.ShowDialog()
