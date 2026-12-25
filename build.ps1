# Builds HalcyonControl.exe and HalcyonControlSetup.exe. Needs Rust (target x86_64-pc-windows-gnu); the first build downloads three small crates.
#   .\build.ps1         build the app and its setup program
#   .\build.ps1 -Test   run the tests only
param([switch]$Test)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
if (Test-Path "$env:USERPROFILE\rust-toolchain\bin") { $env:PATH = "$env:USERPROFILE\rust-toolchain\bin;$env:PATH" }
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $env:TEMP 'HalcyonControlBuild' }
$what = if ($Test) { 'test --lib' } else { 'build --release' }
# The few libraries the LCD renderer uses (crates/lcd) are downloaded once; later builds work offline.
$f = Start-Process cargo "fetch" -WorkingDirectory $root -NoNewWindow -PassThru -Wait
if ($f.ExitCode) { Write-Warning 'cargo fetch failed; building with what is already downloaded.' }
$p = Start-Process cargo "$what --offline" -WorkingDirectory $root -NoNewWindow -PassThru -Wait
if ($p.ExitCode) { exit 1 }
if ($Test) { exit 0 }

# The icon, the manifest, the version and the setup program's contents are added to the finished files.
Add-Type @"
using System; using System.IO; using System.Text; using System.ComponentModel; using System.Runtime.InteropServices;
public static class Res {
    [DllImport("kernel32", CharSet = CharSet.Unicode, SetLastError = true)] static extern IntPtr BeginUpdateResource(string f, bool clear);
    [DllImport("kernel32", SetLastError = true)] static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr id, ushort lang, byte[] d, int n);
    [DllImport("kernel32", SetLastError = true)] static extern bool EndUpdateResource(IntPtr h, bool discard);
    static void Put(IntPtr h, int type, int id, byte[] d) { if (!UpdateResource(h, (IntPtr)type, (IntPtr)id, 0, d, d.Length)) throw new Win32Exception(); }

    public static void Add(string exe, string icon, string manifest, string version, string title, string[] files) {
        IntPtr h = BeginUpdateResource(exe, true);
        if (h == IntPtr.Zero) throw new Win32Exception();
        byte[] ico = File.ReadAllBytes(icon);
        int n = BitConverter.ToUInt16(ico, 4);
        var group = new MemoryStream(); var g = new BinaryWriter(group);
        g.Write(ico, 0, 6);
        for (int i = 0; i < n; i++) {
            int at = 6 + 16 * i, size = BitConverter.ToInt32(ico, at + 8);
            var one = new byte[size];
            Array.Copy(ico, BitConverter.ToInt32(ico, at + 12), one, 0, size);
            Put(h, 3, i + 1, one);
            g.Write(ico, at, 12); g.Write((ushort)(i + 1));
        }
        Put(h, 14, 1, group.ToArray());
        Put(h, 24, 1, File.ReadAllBytes(manifest));
        Put(h, 16, 1, Version(version, title));
        for (int i = 0; i < files.Length; i++) Put(h, 10, 101 + i, File.ReadAllBytes(files[i]));
        if (!EndUpdateResource(h, false)) throw new Win32Exception();
    }

    static byte[] Version(string v, string title) {
        string[] p = v.Split('-')[0].Split('.'); // a pre-release such as 2.5.0-alpha.1 keeps its numbers
        var f = new MemoryStream(); var w = new BinaryWriter(f);
        foreach (uint x in new uint[] { 0xFEEF04BD, 0x10000 }) w.Write(x);
        for (int i = 0; i < 2; i++) { w.Write(uint.Parse(p[0]) << 16 | uint.Parse(p[1])); w.Write(uint.Parse(p[2]) << 16); }
        foreach (uint x in new uint[] { 0x3F, 0, 0x40004, 1, 0, 0, 0 }) w.Write(x);
        byte[] text = Join(Text("FileDescription", title), Text("FileVersion", v), Text("ProductName", "Halcyon Control"), Text("ProductVersion", v));
        return Block("VS_VERSION_INFO", 0, f.ToArray(), f.ToArray().Length, Join(
            Block("StringFileInfo", 1, new byte[0], 0, Block("040904B0", 1, new byte[0], 0, text)),
            Block("VarFileInfo", 1, new byte[0], 0, Block("Translation", 0, new byte[] { 9, 4, 0xB0, 4 }, 4, new byte[0]))));
    }
    static byte[] Text(string k, string v) { return Block(k, 1, Encoding.Unicode.GetBytes(v + "\0"), v.Length + 1, new byte[0]); }
    static byte[] Join(params byte[][] parts) { var m = new MemoryStream(); foreach (var b in parts) { m.Write(b, 0, b.Length); Pad(m); } return m.ToArray(); }
    static void Pad(MemoryStream m) { while (m.Length % 4 != 0) m.WriteByte(0); }
    static byte[] Block(string key, ushort type, byte[] value, int valueLength, byte[] children) {
        var m = new MemoryStream(); var w = new BinaryWriter(m);
        w.Write((ushort)0); w.Write((ushort)valueLength); w.Write(type); w.Write(Encoding.Unicode.GetBytes(key + "\0")); Pad(m);
        w.Write(value); if (children.Length > 0) { Pad(m); w.Write(children); }
        byte[] b = m.ToArray(); b[0] = (byte)b.Length; b[1] = (byte)(b.Length >> 8);
        return b;
    }
}
"@
$version = ([regex]'(?m)^version = "(.+)"').Match((Get-Content "$root\Cargo.toml" -Raw)).Groups[1].Value
$out = Join-Path $env:CARGO_TARGET_DIR 'package'
$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $out, $dist | Out-Null
function Add-Parts($name, $title, $files = @()) {
    Copy-Item "$env:CARGO_TARGET_DIR\release\$name.exe" "$out\$name.exe" -Force
    [Res]::Add("$out\$name.exe", "$root\assets\app.ico", "$root\assets\app.manifest", $version, $title, $files)
}
Add-Parts HalcyonControl 'Halcyon Control' @("$root\assets\fonts\YujiSyuku-Regular.ttf") # the fonts in layout::FONTS, in order
Add-Parts HalcyonService 'Halcyon Control CPU sensor'
Add-Parts HalcyonControlSetup 'Halcyon Control Setup' @("$out\HalcyonControl.exe", "$out\HalcyonService.exe", "$root\pawnio\PawnIO_setup.exe", "$root\pawnio\THIRD-PARTY.txt", "$root\openrgb\LightDrivers.exe")
Copy-Item "$out\HalcyonControl.exe", "$out\HalcyonControlSetup.exe", "$root\openrgb\LightDrivers.exe" $dist -Force
Write-Output "Built HalcyonControl.exe and HalcyonControlSetup.exe $version in $dist"