# hz-shellext.dll 을 꾸러미 없이 직접 불러 IExplorerCommand 동작을 확인 (탐색기·등록 건드리지 않음)
param([string]$Dir = "$PSScriptRoot", [string]$Sample = "")
$ErrorActionPreference = 'Stop'
$src = @'
using System; using System.Runtime.InteropServices; using System.Collections.Generic;
[ComImport, Guid("a08ce4d0-fa25-44ab-b57c-c7b1c323e0b9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IExplorerCommand {
  [PreserveSig] int GetTitle(IntPtr items, out IntPtr name);
  [PreserveSig] int GetIcon(IntPtr items, out IntPtr icon);
  [PreserveSig] int GetToolTip(IntPtr items, out IntPtr tip);
  [PreserveSig] int GetCanonicalName(out Guid g);
  [PreserveSig] int GetState(IntPtr items, int slow, out uint state);
  [PreserveSig] int Invoke(IntPtr items, IntPtr bind);
  [PreserveSig] int GetFlags(out uint flags);
  [PreserveSig] int EnumSubCommands(out IEnumExplorerCommand e);
}
[ComImport, Guid("a88826f8-186f-4987-aade-ea0cef8fbfe8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IEnumExplorerCommand {
  [PreserveSig] int Next(uint celt, [MarshalAs(UnmanagedType.Interface)] out IExplorerCommand cmd, out uint fetched);
  [PreserveSig] int Skip(uint n); [PreserveSig] int Reset(); [PreserveSig] int Clone(out IEnumExplorerCommand e);
}
[ComImport, Guid("00000001-0000-0000-C000-000000000046"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IClassFactory {
  [PreserveSig] int CreateInstance(IntPtr outer, ref Guid riid, [MarshalAs(UnmanagedType.Interface)] out object obj);
  [PreserveSig] int LockServer(int l);
}
public static class HzT {
  [DllImport("kernel32", CharSet=CharSet.Unicode, SetLastError=true)] static extern IntPtr LoadLibraryW(string p);
  [DllImport("kernel32", CharSet=CharSet.Ansi)] static extern IntPtr GetProcAddress(IntPtr h, string n);
  [UnmanagedFunctionPointer(CallingConvention.StdCall)] delegate int GetCO(ref Guid clsid, ref Guid iid, [MarshalAs(UnmanagedType.Interface)] out object o);
  [DllImport("shell32", CharSet=CharSet.Unicode)] static extern int SHCreateItemFromParsingName(string p, IntPtr bc, ref Guid riid, out IntPtr item);
  [DllImport("shell32")] static extern int SHCreateShellItemArrayFromShellItem(IntPtr item, ref Guid riid, out IntPtr arr);
  static string S(IntPtr p) { if (p == IntPtr.Zero) return "(null)"; var s = Marshal.PtrToStringUni(p); Marshal.FreeCoTaskMem(p); return s; }
  static IntPtr Arr(string path) {
    if (string.IsNullOrEmpty(path)) return IntPtr.Zero;
    Guid isi = new Guid("43826d1e-e718-42ee-bc55-a1e261c37bfe"); Guid isa = new Guid("b63ea76d-1f85-456f-a19c-48159efa858b");
    IntPtr it; Marshal.ThrowExceptionForHR(SHCreateItemFromParsingName(path, IntPtr.Zero, ref isi, out it));
    IntPtr a; Marshal.ThrowExceptionForHR(SHCreateShellItemArrayFromShellItem(it, ref isa, out a)); Marshal.Release(it); return a;
  }
  public static List<string> Run(string dll, string sample, string sample2) {
    var o = new List<string>();
    IntPtr h = LoadLibraryW(dll); if (h == IntPtr.Zero) throw new Exception("LoadLibrary " + Marshal.GetLastWin32Error());
    var f = (GetCO)Marshal.GetDelegateForFunctionPointer(GetProcAddress(h, "DllGetClassObject"), typeof(GetCO));
    Guid clsid = new Guid("5b1e7a3c-2d4f-4c8b-9a61-7e3d2f1c0a55"); Guid icf = typeof(IClassFactory).GUID; Guid iec = typeof(IExplorerCommand).GUID;
    object fo; int hr = f(ref clsid, ref icf, out fo); o.Add("DllGetClassObject hr=0x" + hr.ToString("x8"));
    Guid bad = Guid.NewGuid(); object x; o.Add("wrong clsid hr=0x" + f(ref bad, ref icf, out x).ToString("x8"));
    object co; hr = ((IClassFactory)fo).CreateInstance(IntPtr.Zero, ref iec, out co); o.Add("CreateInstance hr=0x" + hr.ToString("x8"));
    var root = (IExplorerCommand)co; IntPtr p; uint fl, st;
    root.GetTitle(IntPtr.Zero, out p); o.Add("root title=" + S(p));
    root.GetIcon(IntPtr.Zero, out p); o.Add("root icon=" + S(p));
    root.GetFlags(out fl); o.Add("root flags=" + fl);
    foreach (var smp in new[] { sample, sample2 }) {
      IntPtr a = Arr(smp); root.GetState(a, 0, out st); o.Add("[" + System.IO.Path.GetFileName(smp) + "] root state=" + st);
      IEnumExplorerCommand e; root.EnumSubCommands(out e);
      IExplorerCommand c; uint got;
      while (e.Next(1, out c, out got) == 0 && got == 1) {
        c.GetTitle(a, out p); string t = S(p); c.GetState(a, 0, out st); c.GetFlags(out fl);
        o.Add("   sub '" + t + "' state=" + st + " flags=" + fl);
      }
      if (a != IntPtr.Zero) Marshal.Release(a);
    }
    return o;
  }
}
'@
Add-Type -TypeDefinition $src
$txt = Join-Path $Dir 'sample-hz.txt'; Set-Content $txt 'hello' -Encoding UTF8
$zip = Join-Path $Dir 'sample-hz.zip'; if (-not (Test-Path $zip)) { Compress-Archive $txt $zip -Force }
[HzT]::Run((Join-Path $Dir 'hz-shellext.dll'), $zip, $txt)
Remove-Item $txt, $zip -Force
