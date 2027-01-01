import type {PanelScope} from './work.mjs';

/** Maximum open documents, per-document history, text units, search units and returned hits. */
export declare const editorLimits:Readonly<Record<'tabs'|'history'|'units'|'needle'|'matches',number>>;
/** Active tab and half-open UTF-16 selection. Use the exact object for subsequent operations. */
export type EditorSnapshot = Readonly<{
  id:string, tabs:readonly string[], version:number, text:string, start:number, end:number,
  canUndo:boolean, canRedo:boolean
}>;
/** One single-use preview. The original object is required to apply it. */
export type EditorReview = Readonly<{
  id:string, version:number, start:number, end:number, before:string, after:string
}>;
/** One case-sensitive literal match. Line numbers start at one. */
export type EditorMatch = {id:string,line:number,start:number,end:number};
/** Synchronous model. Mutations require the current snapshot and return the next one. */
export interface EditorWorkspace {
  /** Read the active view. */
  snapshot():EditorSnapshot;
  /** Create and select a blank document. */
  open(expected:EditorSnapshot):EditorSnapshot;
  /** Switch to an existing tab. */
  activate(expected:EditorSnapshot,id:string):EditorSnapshot;
  /** Discard the active document. Closing the last tab is rejected. */
  close(expected:EditorSnapshot):EditorSnapshot;
  /** Set the selection without changing the content version. */
  select(expected:EditorSnapshot,start:number,end:number):EditorSnapshot;
  /** Record manual input and the resulting selection, once per committed edit. */
  edit(expected:EditorSnapshot,text:string,start:number,end:number):EditorSnapshot;
  /** Restore the prior text and selection at a new version. */
  undo(expected:EditorSnapshot):EditorSnapshot;
  /** Repeat an undone edit at a new version. */
  redo(expected:EditorSnapshot):EditorSnapshot;
  /** Preview an insertion, deletion or replacement, superseding any pending proposal. */
  review(expected:EditorSnapshot,after:string):EditorReview;
  /** Invalidate the pending review. */
  cancel(expected:EditorSnapshot):void;
  /** Apply the exact current proposal as one history entry. */
  confirm(expected:EditorSnapshot,proposal:EditorReview):EditorSnapshot;
  /** Find the selection across all open tabs, including overlapping matches. */
  references(expected:EditorSnapshot):{matches:EditorMatch[],truncated:boolean};
  /** Discard all documents. Parent disposal also ends the editor lifetime. */
  dispose():void;
}
/** Create one blank document in an isolated child of the panel scope. */
export declare function createEditorWorkspace(parent:PanelScope):EditorWorkspace;
