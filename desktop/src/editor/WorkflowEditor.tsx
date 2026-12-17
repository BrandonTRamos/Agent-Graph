import {useState,useEffect} from "react";
import {invoke} from "@tauri-apps/api/core";
import {Braces, CheckCircle2, GitBranch, Save, Timer, X} from "lucide-react";
import {Graph} from "./Graph";
import type {Definition, Step, Source, Workflow} from "./definition";
import "./editor.css";

interface Props {
  source: Source;
  initial?: Workflow;
  disabled: boolean;
  onExit: (saved?: Workflow) => void;
}

export function WorkflowEditor({source, initial, disabled, onExit}: Props) {
  const [saved, setSaved] = useState(initial);
  const [draft, setDraft] = useState<Definition>(initial?.definition ?? {
    name:source.file.replace(/\.workflow\.json$/, ""), version:1,
    inputs:{type:"object",properties:{}}, steps:[]
  });
  const [selected, select] = useState("");
  const step = draft.steps.find(s=>s.id===selected);
  const [error, setError] = useState("");
  const [busy,setBusy] = useState(false);
  const dirty = saved?.definition!==draft;
  const [external,setExternal]=useState("");
  const [confirm,setConfirm]=useState<"close"|"reload">();
  function load(){
    return invoke<Workflow>("act",{operation:{op:"loadWorkflow",source}});
  }
  useEffect(()=>{
    if (!saved || disabled || busy) return;
    let stopped=false;
    let timer:number;
    async function check(){
      try {
        const disk=await load();
        if(!stopped) setExternal(disk.revision!==saved!.revision || JSON.stringify(disk.files)!==JSON.stringify(saved!.files) ? "Changed on disk" : "");
      } catch(e) {
        if(!stopped) setExternal("Cannot check disk · "+String(e));
      }
      if(!stopped) timer=window.setTimeout(check,3000);
    }
    void check();
    return ()=>{stopped=true;clearTimeout(timer)};
  },[saved,source,disabled,busy]);
  function edit(next:Definition){
    setConfirm(undefined);
    setError("");
    setDraft(next);
  }
  function update(patch:Partial<Step>){
    edit({...draft,steps:draft.steps.map(s=>s===step?{...s,...patch}:s)});
  }
  function add(wait:boolean){
    let index=draft.steps.length+1;
    while(draft.steps.some(s=>s.id==="step"+index)) index++;
    const id="step"+index;
    const next:Step={id,name:wait?"Wait":"Data",...(wait?{waitSeconds:1}:{}),
      outputs:{type:"object",properties:{}}, result:{},
      position:{x:0,y:draft.steps.length*120}};
    const steps=draft.steps.map(s=>s===step && !s.next?.length?{...s,next:[{to:id}]}:s);
    edit({...draft,steps:[...steps,next]});
    select(id);
  }
  async function request(action:"save"|"reload"){
    if(action==="reload" && dirty && confirm!=="reload") return setConfirm("reload");
    setConfirm(undefined);
    setBusy(true);
    try {
      const result = action==="reload"?await load():await invoke<Workflow>("act",{operation:{op:"saveWorkflow",source,definition:draft,revision:saved?.revision}});
      setExternal("");
      setSaved(result);
      edit(result.definition);
    } catch(e) {setError(String(e))}
    finally {setBusy(false)}
  }
  return <div className="ed-frame" inert={busy}>
    <div className="ed-head">
      <div><small><GitBranch/> {source.project??"Global"} / {source.file}</small><h1 id="workflow-title">{draft.name||"Untitled Workflow"}</h1></div>
      {saved&&<button disabled={disabled} onClick={()=>request("reload")}>Reload</button>}
      <button disabled={disabled} onClick={()=>request("save")}><Save/>Save</button>
      <button onClick={()=>dirty?setConfirm("close"):onExit(saved)} aria-label="Close editor"><X/></button>
    </div>
    <div className="ed-body">
      <div className="ed-library">
        <b>Add step</b><small>{step?"After "+(step.name||step.id):"Step library"}</small>
        <button onClick={()=>add(false)}><Braces/>Data</button>
        <button onClick={()=>add(true)}><Timer/>Wait</button>
      </div>
      <Graph draft={draft} selected={selected} select={select}/>
      <div className="ed-inspector">
        {step?<><b>{step.waitSeconds?"Wait":"Data"} Step</b><small>{step.id}</small>
          <label>Step name<input name="stepName" value={step.name??""} onChange={e=>update({name:e.target.value})}/></label>
        </>:<label>Workflow name<input name="workflowName" value={draft.name} onChange={e=>edit({...draft,name:e.target.value})}/></label>}
      </div>
    </div>
    <div className="ed-foot">
    {confirm?<><span>Discard unsaved changes?</span><button onClick={()=>setConfirm(undefined)}>Keep editing</button>
      {confirm==="close"?<button onClick={()=>onExit(saved)}>Discard and close</button>:<button onClick={()=>request("reload")}>Discard and reload</button>}</>:<>
    {external&&<span role="alert">{external}</span>}{error?<span role="alert">{error}</span>:dirty?"Unsaved changes":<><CheckCircle2/> Saved</>} · {draft.steps.length} Steps</>}</div>
  </div>
}
