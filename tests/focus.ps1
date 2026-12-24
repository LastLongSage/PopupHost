$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @'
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
'@
$exe=Join-Path $PSScriptRoot '../target/release/popuphost.exe'
foreach($pinned in $false,$true){
    $dir=New-Item -ItemType Directory -Path (Join-Path $PSScriptRoot "../target/pin-$([guid]::NewGuid())")
    $env:POPUPHOST_HOME=$dir.FullName
    $env:POPUPHOST_PORT=Get-Random -Minimum 31000 -Maximum 48000
    @{pinned=$pinned} | ConvertTo-Json | Set-Content "$dir/settings.json" -Encoding utf8
    $process=Start-Process -FilePath $exe -WindowStyle Hidden -ArgumentList '--background' -PassThru
    try {
        $base="http://127.0.0.1:$env:POPUPHOST_PORT/v1"
        Start-Sleep -Milliseconds 850
        $headers=@{Authorization="Bearer $(Get-Content "$dir/token" -Raw)"}
        function New-TestSession {
            (Invoke-RestMethod "$base/sessions" -NoProxy -Headers $headers -Method Post -ContentType application/json -Body '{"source":"same request"}').id
        }
        $first=New-TestSession
        Start-Sleep -Milliseconds 500
        $before=[PopupWindows]::Find($process.Id)
        if ($before.Length -ne 1) {throw "First popup missing"}
        $old=$before[0]
        "Pinned=$pinned first=$old active=$([PopupWindows]::GetForegroundWindow() -eq $old)"
        if([PopupWindows]::GetWindowLongW($old,-20) -band 8){throw 'Unexpected WS_EX_TOPMOST'}
        $second=New-TestSession
        Start-Sleep -Milliseconds 750
        $after=[PopupWindows]::Find($process.Id)
        "New window handles: $after"
        if ($first -eq $second -or !($after | Where-Object {$_ -ne $old})) {throw 'Reused window or session'}
        if ($after.Contains($old) -ne $pinned){throw 'Incorrect blur behavior'}
        $response=Invoke-WebRequest "$base/sessions/$first/append" -NoProxy -Headers $headers -Method Post -ContentType application/json -Body '{"text":"update"}' -SkipHttpErrorCheck
        if($response.StatusCode -ne $(if($pinned){204}else{404})){throw 'Wrong session lifetime'}
        if($pinned){
            [void][PopupWindows]::PostMessageW($old,16,0,0)
            Start-Sleep -Milliseconds 450
            if([PopupWindows]::Find($process.Id).Contains($old)){throw 'Manual close failed'}
        }
        if((Invoke-RestMethod "$base/health" -NoProxy -Headers $headers) -ne 'PopupHost'){throw 'Host stopped'}
        'PASS'
    }finally{if(!$process.HasExited){$process.Kill()}}
}
