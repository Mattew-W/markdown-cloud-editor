-- 为现有文档建立版本快照。执行前请备份数据库，迁移期间文档写入会短暂等待。
BEGIN;

-- 锁住文档写入，保证初始快照与触发器启用之间没有更新遗漏。
LOCK TABLE documents IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE document_history (
    document_id UUID NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    version INTEGER NOT NULL CHECK (version > 0),
    title VARCHAR(255) NOT NULL,
    content TEXT NOT NULL CHECK (octet_length(content) <= 262144),
    created_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (document_id, version)
);

CREATE TABLE document_restore_operations (
    document_id UUID NOT NULL REFERENCES documents(id) ON DELETE CASCADE,
    operation_id UUID NOT NULL,
    source_version INTEGER NOT NULL CHECK (source_version > 0),
    expected_version INTEGER NOT NULL CHECK (expected_version > 0),
    result_version INTEGER NOT NULL CHECK (result_version > 0),
    result_updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (document_id, operation_id)
);

INSERT INTO document_history (document_id, version, title, content, created_at)
SELECT id, version, title, content, updated_at FROM documents;

CREATE FUNCTION capture_document_history() RETURNS trigger
LANGUAGE plpgsql AS $function$
BEGIN
    IF TG_OP = 'INSERT' OR NEW.version IS DISTINCT FROM OLD.version THEN
        INSERT INTO document_history (document_id, version, title, content, created_at)
        VALUES (NEW.id, NEW.version, NEW.title, NEW.content, NEW.updated_at);
    END IF;
    RETURN NEW;
END;
$function$;

CREATE TRIGGER document_history_snapshot
AFTER INSERT OR UPDATE OF version ON documents
FOR EACH ROW EXECUTE FUNCTION capture_document_history();

COMMIT;
