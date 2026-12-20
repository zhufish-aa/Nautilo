-- Join only adjacent historical fragments whose full text is confirmed by a
-- final receipt or one native message stream in the same run.
CREATE TEMP TABLE timeline_late_text_repair AS
WITH fragments AS (
    SELECT session_id, run_id, seq, json_extract(content, '$.text') AS text,
           json_extract(content, '$.sourceKind') AS source_kind,
           seq - ROW_NUMBER() OVER (
               PARTITION BY session_id, run_id, json_extract(content, '$.sourceKind') ORDER BY seq
           ) AS segment
    FROM timeline_blocks
    WHERE kind = 'late_result' AND call_id IS NULL AND sealed = 1
      AND json_type(content, '$.text') = 'text'
), joined AS (
    SELECT session_id, run_id, source_kind, MIN(seq) AS first_seq, MAX(seq) AS last_seq,
           COUNT(*) AS fragments, GROUP_CONCAT(text, '' ORDER BY seq) AS text
    FROM fragments GROUP BY session_id, run_id, source_kind, segment
    HAVING COUNT(*) > 1
)
SELECT joined.* FROM joined
WHERE EXISTS (
    SELECT 1 FROM runtime_events AS event
    WHERE event.session_id = joined.session_id AND event.run_id IS joined.run_id
      AND json_extract(event.data, '$.type') =
          CASE joined.source_kind WHEN 'thinking' THEN 'agent.thinking_summary' ELSE 'agent.message' END
      AND json_extract(event.data, '$.payload.text') = joined.text
) OR EXISTS (
    SELECT 1 FROM runtime_events AS event
    WHERE event.session_id = joined.session_id AND event.run_id IS joined.run_id
      AND json_extract(event.data, '$.type') =
          CASE joined.source_kind WHEN 'thinking' THEN 'agent.thinking_delta' ELSE 'agent.message_delta' END
      AND json_type(event.data, '$.payload.messageId') = 'text'
      AND json_extract(event.data, '$.payload.text') != ''
    GROUP BY json_extract(event.data, '$.payload.messageId')
    HAVING COUNT(*) = joined.fragments
       AND GROUP_CONCAT(json_extract(event.data, '$.payload.text'), '' ORDER BY event.sequence, event.rowid) = joined.text
);

DROP TRIGGER timeline_block_immutable;
UPDATE timeline_blocks AS block
SET content = json_set(block.content, '$.text', repair.text)
FROM timeline_late_text_repair AS repair
WHERE block.session_id = repair.session_id AND block.seq = repair.first_seq;

DELETE FROM timeline_blocks AS block
WHERE EXISTS (
    SELECT 1 FROM timeline_late_text_repair AS repair
    WHERE block.session_id = repair.session_id AND block.seq > repair.first_seq AND block.seq <= repair.last_seq
);

INSERT INTO timeline_changes (session_id, revision, data)
SELECT affected.session_id, COALESCE(MAX(previous.revision), 0) + 2, '{"operations":[]}'
FROM (SELECT DISTINCT session_id FROM timeline_late_text_repair) AS affected
LEFT JOIN timeline_changes AS previous ON previous.session_id = affected.session_id
GROUP BY affected.session_id;

DELETE FROM timeline_changes AS stale
WHERE stale.session_id IN (SELECT session_id FROM timeline_late_text_repair)
  AND stale.revision < (SELECT MAX(revision) FROM timeline_changes WHERE session_id = stale.session_id);

DROP TABLE timeline_late_text_repair;
