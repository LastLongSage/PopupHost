using System;
using System.Text;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class PopupWindows {
 delegate bool Inspect(IntPtr window,IntPtr param);
 [DllImport("user32.dll")] static extern bool EnumWindows(Inspect cb,IntPtr param);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr handle,out int pid);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr handle);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder title,int max);
 [DllImport("user32.dll")] public static extern int GetWindowLongW(IntPtr h, int n);
 [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr h,int msg,int wp,int lp);
 [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
 [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hwnd, IntPtr after, int x, int y, int w, int h, uint flags);
 public static IntPtr[] Find(int target) {
    var handles=new List<IntPtr>();
    EnumWindows((h,p)=>{int id; GetWindowThreadProcessId(h,out id);
      if(target==id && IsWindowVisible(h)) {
        var title=new StringBuilder(64); GetWindowText(h,title,64);
        if(title.ToString()=="PopupHost") handles.Add(h);
      }
      return true;
    },IntPtr.Zero);
    return handles.ToArray();
 }
}
