import {createServer} from 'node:http';
import {once} from 'node:events';
import {execFile,execFileSync} from 'node:child_process';
import {promisify} from 'node:util';
import {mkdtempSync,copyFileSync,writeFileSync,readFileSync} from 'node:fs';
import {resolve,join} from 'node:path';
import assert from 'node:assert/strict';
import {DatabaseSync} from 'node:sqlite';
import {runInNewContext} from 'node:vm';

const dir=mkdtempSync(resolve("target/smoke-"));
for (const exe of ["cli.exe","popuphost.exe"]) copyFileSync("target/release/"+exe, join(dir,exe));
// Keep the test window open if an unrelated app takes focus. focus.ps1 tests blur.
writeFileSync(join(dir,'settings.json'),JSON.stringify({pinned:true}));
const requests=[];
const server=createServer(async(req,res)=>{
  let body="";
  req.setEncoding("utf8");
  for await (const chunk of req) body+=chunk;
  requests.push(JSON.parse(body));
  assert.equal(req.headers.authorization,"Bearer mock");
  res.writeHead(200,{"content-type":"text/event-stream"});
  for (const content of ["你好","，世界！"]) {
    res.write("data: "+JSON.stringify({choices:[{delta:{content}}]})+"\n\n");
    await new Promise(r=>setTimeout(r,180));
  }
  res.end("data: [DONE]\n\n");
});
server.listen(0,"127.0.0.1");
await once(server,'listening');
const cfg={...JSON.parse(readFileSync("cli.conf.example","utf8")),url:"http://127.0.0.1:"+server.address().port,tokenkey:"mock"};
const env={...process.env,POPUPHOST_HOME:dir,POPUPHOST_PORT:String(20000+process.pid%20000)};
const ps=command=>execFileSync('powershell.exe',['-NoProfile','-Command',
  '$p=Get-Process popuphost -ErrorAction SilentlyContinue | Where-Object {$_.Path -eq (Join-Path $env:POPUPHOST_HOME popuphost.exe)}; '+command],{env,encoding:"utf8"}).trim();
const run=async()=>{
  writeFileSync(join(dir,"cli.conf"),JSON.stringify(cfg));
  await promisify(execFile)(join(dir,"cli.exe"),["-i","Hello, world!"],{env,timeout:15000});
};
try {
  await run();
  assert.equal(requests[0].messages[1].content,"Hello, world!");
  assert.match(requests[0].messages[0].content,/简体中文/);
  assert.equal(requests[0].stream,true);
  const db=new DatabaseSync(join(dir,"cache.sqlite"),{readOnly:true});
  assert.equal(db.prepare("select output from translations").get().output,"你好，世界！");
  db.close();
  const pid=ps('$p.Id');
  assert.ok(pid);
  const windowScript = `
    Add-Type -Path ./tests/PopupWindows.cs
    $handles=[PopupWindows]::Find($p.Id)
    if ($handles.Length -ne 1) {throw 'Expected one test popup'}
    $hwnd=$handles[0]
  `;
  assert.equal(ps(windowScript+'[PopupWindows]::SetWindowPos($hwnd,[IntPtr]::Zero,0,0,780,580,6)'),'True');
  await new Promise(r=>setTimeout(r,400));
  const bounds=windowScript+`
    Add-Type -AssemblyName UIAutomationClient
    $win=[System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
    $win.Current.BoundingRectangle.Size.ToString()
  `;
  const resized=ps(bounds);
  assert.notEqual(resized,'');
  assert.equal(ps(windowScript+'[PopupWindows]::PostMessageW($hwnd,16,0,0)'),'True');
  await new Promise(r=>setTimeout(r,400));
  console.log("Saved size",readFileSync(join(dir,"size.json"),"utf8"));
  // First invocation used the embedded layout. A custom button should not invalidate the cache.
  const layout=JSON.parse(readFileSync("translation.json","utf8"));
  layout.body.push({type:"row",children:[{type:"spacer"},{type:"button",label:"Copy",action:"copy",target:"result"}]});
  writeFileSync(join(dir,"translation.json"),JSON.stringify(layout));
  await run();
  assert.equal(ps('$p.Id'),pid);

  assert.equal(ps(bounds),resized);
  assert.equal(requests.length,1);
  const url='http://127.0.0.1:'+env.POPUPHOST_PORT+'/v1/sessions';
  const headers={'Content-Type':'application/json',Authorization:'Bearer '+readFileSync(join(dir,'token'),'utf8')};
  const create=icon=>fetch(url,{method:'POST',headers,body:JSON.stringify({source:'Test',icon})});
  assert.equal((await create('invalid!')).status,400);
  const custom=await create('data:image/png;base64,'+readFileSync('assets/popup.ico').subarray(22).toString('base64'));
  assert.equal(custom.status,200);
  assert.equal((await create()).status,200);
  cfg.target_language="日本語";
  await run();
  assert.equal(requests.length,2);
  // Exercise the MioClip action with a mock host and the actual packaged CLI.
  const extension=resolve('ext/PopupHostTranslate.mioclipext');
  const manifest=JSON.parse(readFileSync(join(extension,'Config.json'),'utf8'));
  const script=readFileSync(join(extension,manifest.actions[0]['javascript file']),'utf8');
  const selection='  He said "Hello" & %PATH% | 世界\r\n第二行 🪐\\';
  let launched, failure;
  const mioclip={
    input:{text:selection},options:{exe_path:join(dir,'cli.exe')},
    showFailure(message){failure=message;},
    spawn(exe,args,opts){
      assert.equal(exe,join(dir,'cli.exe'));
      assert.deepEqual([...args],['-i',selection]);
      assert.equal(opts.showWindow,false);
      launched=promisify(execFile)(exe,args,{env,timeout:15000});
      return {ok:true};
    }
  };
  runInNewContext(script,{mioclip});
  assert.equal(failure,undefined);
  assert.ok(launched);
  await launched;
  assert.equal(requests[2].messages[1].content,selection);
  mioclip.spawn=()=>({ok:false,error:'missing'});
  runInNewContext(script,{mioclip});
  assert.match(failure,/missing/);
  failure=undefined;
  mioclip.input.text='  \n';
  runInNewContext(script,{mioclip});
  assert.equal(failure,undefined);
  console.log("PASS",dir);
} finally {
  server.close();
  ps('if ($p) { $p | Stop-Process }');
}
