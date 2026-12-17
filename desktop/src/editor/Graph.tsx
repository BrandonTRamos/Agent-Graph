import {ReactFlow, Handle, Position, Controls, type Node,type NodeProps} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import {Timer, Braces, GripVertical} from "lucide-react";
import type {Definition,Step} from "./definition";

type Card=Node<{step:Step, active:boolean},"editorStep">;

function StepCard({data:{step,active}}:NodeProps<Card>){
 return <div className="ed-card" aria-current={active}>
   <Handle type="target" position={Position.Top}/>
   <span className="ed-symbol">{step.waitSeconds?<Timer/>:<Braces/>}</span>
   <div><b>{step.name||step.id}</b><small>{step.waitSeconds?step.waitSeconds+" s":"Data"} · {step.id}</small></div>
   <GripVertical/>
   <Handle type="source" position={Position.Bottom}/>
 </div>
}
const nodeTypes={editorStep:StepCard};

export function Graph({draft,selected,select}:{draft:Definition,selected:string,select:(id:string)=>void}){
 const nodes:Card[]=draft.steps.map((step,i)=>({
  id:step.id,ariaLabel:"Step "+step.id,type:"editorStep",position:{x:step.position?.x??0,y:step.position?.y??i*120},
  data:{step,active:selected===step.id}
 }));
 const edges=draft.steps.flatMap(step=>step.next?.map((edge,i)=>({id:step.id+":"+i,source:step.id,target:edge.to}))??[]);
 return <div className="ed-stage">
  {!nodes.length?<strong>Add your first Step</strong>:<ReactFlow nodes={nodes} nodeTypes={nodeTypes} edges={edges} fitView fitViewOptions={{maxZoom:1.1}}
    onNodeClick={(_,node)=>select(node.id)} onPaneClick={()=>select("")}>
    <Controls showInteractive={false}/>
  </ReactFlow>}
 </div>
}
