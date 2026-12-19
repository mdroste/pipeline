-- Receipts and structured results imported from a project package ran on the
-- sender's computer. Search names them as imported so neither a researcher nor
-- an assistant mistakes them for runs on this computer. Only the two provenance
-- labels change; every other row is defined exactly as in migration 027.
DROP VIEW research_search_sources;
CREATE VIEW research_search_sources AS
 SELECT p.workspace_id,'paper:'||pr.id object_key,'paper' kind,pr.id id,pr.content_hash revision,p.title title,'' body,pr.text_reference text_reference,'captured document' provenance,CASE WHEN pr.text_reference IS NULL THEN 'unavailable' ELSE 'full' END access,CASE WHEN json_extract(pr.extraction_json,'$.status')='complete' THEN 'complete' ELSE 'partial' END completeness FROM papers p JOIN paper_revisions pr ON pr.paper_id=p.id
 UNION ALL SELECT s.workspace_id,'source:'||v.id,'source',v.id,COALESCE(v.content_hash,v.created_at),CASE WHEN s.citation_key IS NOT NULL THEN s.title||' ['||s.citation_key||']' ELSE s.title END,s.identifiers_json,v.text_reference,v.acquired_via,v.access_state,CASE WHEN v.access_state='full' THEN 'complete' ELSE 'metadata_or_partial' END FROM sources s JOIN source_versions v ON v.source_id=s.id
 UNION ALL SELECT n.workspace_id,'note:'||n.id||':'||n.revision,'note',n.id,n.revision,n.title,n.body,NULL,n.provenance,'local','complete' FROM desk_note_versions n
 UNION ALL SELECT workspace_id,'record:'||id||':'||revision,'record',id,CAST(revision AS TEXT),kind,body_json,NULL,'project record','local','complete' FROM project_records WHERE kind NOT IN ('inventory','home','checkpoint','application')
 UNION ALL SELECT workspace_id,'record:'||object_id||':'||revision,'record',object_id,CAST(revision AS TEXT),kind,body_json,NULL,'historical project record','local','complete' FROM project_record_history WHERE kind NOT IN ('inventory','home','checkpoint','application')
 UNION ALL SELECT s.workspace_id,'message:'||i.id,'message',i.id,i.updated_at,s.title,i.payload_json,NULL,'conversation / unaccepted','local','complete' FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id JOIN sessions s ON s.id=b.session_id WHERE s.workspace_id IS NOT NULL AND i.is_final=1 AND i.item_kind IN ('userMessage','agentMessage','user_message','agent_message')
 UNION ALL SELECT workspace_id,'execution:'||id,'execution',id,created_at,adapter||' / '||outcome,output_manifest_json,NULL,CASE WHEN NOT json_valid(validation_json) THEN 'execution receipt' WHEN json_extract(validation_json,'$.importedFrom') IS NOT NULL THEN 'imported execution receipt' ELSE 'execution receipt' END,'local','declared_only' FROM research_executions
 UNION ALL SELECT e.workspace_id,'result:'||sr.id,'result',sr.id,sr.created_at,sr.result_id,sr.body_json,NULL,CASE WHEN NOT json_valid(e.validation_json) THEN 'structured result' WHEN json_extract(e.validation_json,'$.importedFrom') IS NOT NULL THEN 'imported structured result' ELSE 'structured result' END,'local','declared_only' FROM structured_results sr JOIN research_executions e ON e.id=sr.execution_id
 UNION ALL SELECT c.workspace_id,'claim:'||v.id,'claim',v.id,CAST(v.version AS TEXT),v.claim_text,v.claim_text,NULL,c.workflow_state||' / '||v.origin,'local','complete' FROM claims c JOIN claim_versions v ON v.claim_id=c.id
 UNION ALL SELECT workspace_id,'artifact:'||id,'artifact',id,content_hash,media_kind||' artifact',json_object('artifactId',id,'mediaKind',media_kind,'contentHash',content_hash,'sizeBytes',size_bytes),NULL,origin,'local','metadata_only' FROM artifacts WHERE origin NOT IN ('dataset','execution_plan')
 UNION ALL SELECT workspace_id,'desk:'||id,kind,id,content_hash,title,CASE WHEN kind='dataset' THEN json_remove(body_json,'$.rows','$.previewRows') ELSE body_json END,NULL,'researcher declaration','local','complete' FROM desk_records WHERE kind NOT IN ('execution_plan','acquisition','relation','experiment_plan','figure_recipe','capsule_import','monitor');
-- Rebuild the search projection of every project holding imported runs, so
-- their indexed provenance matches the view.
UPDATE research_index_state SET generation=generation+1,cursor='',byte_offset=0,complete=0
 WHERE workspace_id IN (SELECT workspace_id FROM research_executions
  WHERE CASE WHEN json_valid(validation_json) THEN json_extract(validation_json,'$.importedFrom') END IS NOT NULL);
