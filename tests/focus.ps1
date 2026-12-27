$ErrorActionPreference='Stop'
Add-Type -Path (Join-Path $PSScriptRoot 'PopupWindows.cs')
Add-Type -AssemblyName UIAutomationClient
function Get-TestPin($handle) {
    $window=[System.Windows.Automation.AutomationElement]::FromHandle($handle)
    $elements=$window.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition)
    foreach($element in $elements){
        if($element.Current.Name -match '^(失焦关闭|已固定|已置顶) · 点击'){
            return $element
        }
    }
    throw 'Pin button missing'
}
function Invoke-TestPin($handle) {
    (Get-TestPin $handle).GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
}
function Send-TestEscape($handle) {
    [void][PopupWindows]::PostMessageW($handle,0x100,27,0x00010001)
    Start-Sleep -Milliseconds 200
    [void][PopupWindows]::PostMessageW($handle,0x100,27,0x40010001)
    [void][PopupWindows]::PostMessageW($handle,0x101,27,0xc0010001)
    Start-Sleep -Milliseconds 250
}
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
        for($i=0;$i -lt 30;$i++){
            Start-Sleep -Milliseconds 100
            $before=[PopupWindows]::Find($process.Id)
            if ($before.Length -eq 1){break}
        }
        Start-Sleep -Milliseconds 400
        if ($before.Length -ne 1) {throw "First popup missing"}
        $old=$before[0]
        "Pinned=$pinned first=$old active=$([PopupWindows]::GetForegroundWindow() -eq $old)"
        if([PopupWindows]::GetWindowLongW($old,-20) -band 8){throw 'Unexpected WS_EX_TOPMOST'}
        $steps=if($pinned){@($true)}else{@($false,$true,$false)}
        foreach($expected in $steps){
            Invoke-TestPin $old
            Start-Sleep -Milliseconds 450
            $top=[bool]([PopupWindows]::GetWindowLongW($old,-20) -band 8)
            if($top -ne $expected){throw "Expected topmost=$expected, got $top"}
        }
        $second=New-TestSession
        Start-Sleep -Milliseconds 750
        $after=[PopupWindows]::Find($process.Id)
        "New window handles: $after"
        if ($first -eq $second -or !($after | Where-Object {$_ -ne $old})) {throw 'Reused window or session'}
        if ($after.Contains($old) -ne $pinned){throw 'Incorrect blur behavior'}
        $response=Invoke-WebRequest "$base/sessions/$first/append" -NoProxy -Headers $headers -Method Post -ContentType application/json -Body '{"text":"update"}' -SkipHttpErrorCheck
        if($response.StatusCode -ne $(if($pinned){204}else{404})){throw 'Wrong session lifetime'}
        if($pinned){
            if(!([PopupWindows]::GetWindowLongW($old,-20) -band 8)){throw 'Lost topmost on blur'}
            $active=[PopupWindows]::GetForegroundWindow()
            if($active -eq $old -or !$after.Contains($active)){throw 'New popup did not activate'}
            Send-TestEscape $old
            if((Get-TestPin $old).Current.Name -notlike '已置顶*'){throw 'Inactive popup handled Escape'}
            Invoke-TestPin $active
            Start-Sleep -Milliseconds 400
            if(!([PopupWindows]::GetWindowLongW($active,-20) -band 8)){throw 'Expected topmost'}
            Send-TestEscape $active
            if(([PopupWindows]::GetWindowLongW($active,-20) -band 8) -or (Get-TestPin $active).Current.Name -notlike '已固定*'){throw 'Expected fixed'}
            Send-TestEscape $active
            if((Get-TestPin $active).Current.Name -notlike '失焦关闭*'){throw 'Expected auto close'}
            Send-TestEscape $active
            if([PopupWindows]::Find($process.Id).Contains($active)){throw 'Escape failed to close'}
            if((Get-TestPin $old).Current.Name -notlike '已置顶*'){throw 'Other popup changed'}
            [void][PopupWindows]::PostMessageW($old,16,0,0)
            Start-Sleep -Milliseconds 450
            if([PopupWindows]::Find($process.Id).Contains($old)){throw 'Manual close failed'}
        }
        if((Invoke-RestMethod "$base/health" -NoProxy -Headers $headers) -ne 'PopupHost'){throw 'Host stopped'}
        'PASS'
    }finally{if(!$process.HasExited){$process.Kill()}}
}
