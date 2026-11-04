-- Full-text search over the three things a user actually searches for (F-66).
--
-- FTS5 external-content tables: the index stores only the tokenizer's view, and
-- `content_rowid` points back at the base table. That avoids duplicating every
-- title in the database, at the cost of needing the sync triggers below to keep
-- the index honest.
--
-- Triggers, not application code, maintain the index. Doing it in the repository
-- would mean a bulk `INSERT` (the pipeline's batch upsert) or a `VACUUM` could
-- silently desynchronise the index, and the symptom would be a search that
-- quietly misses rows.

CREATE VIRTUAL TABLE opportunities_fts USING fts5 (
    title,
    organizer,
    location,
    skills,
    content = 'opportunities',
    content_rowid = 'rowid',
    tokenize = 'porter unicode61'
);

CREATE TRIGGER opportunities_fts_insert AFTER INSERT ON opportunities BEGIN
    INSERT INTO opportunities_fts (rowid, title, organizer, location, skills)
    VALUES (new.rowid, new.title, new.organizer, COALESCE(new.location, ''), new.skills);
END;

CREATE TRIGGER opportunities_fts_delete AFTER DELETE ON opportunities BEGIN
    INSERT INTO opportunities_fts (opportunities_fts, rowid, title, organizer, location, skills)
    VALUES ('delete', old.rowid, old.title, old.organizer, COALESCE(old.location, ''), old.skills);
END;

CREATE TRIGGER opportunities_fts_update AFTER UPDATE ON opportunities BEGIN
    INSERT INTO opportunities_fts (opportunities_fts, rowid, title, organizer, location, skills)
    VALUES ('delete', old.rowid, old.title, old.organizer, COALESCE(old.location, ''), old.skills);
    INSERT INTO opportunities_fts (rowid, title, organizer, location, skills)
    VALUES (new.rowid, new.title, new.organizer, COALESCE(new.location, ''), new.skills);
END;

CREATE VIRTUAL TABLE resources_fts USING fts5 (
    title,
    description,
    skill_tags,
    content = 'resources',
    content_rowid = 'rowid',
    tokenize = 'porter unicode61'
);

CREATE TRIGGER resources_fts_insert AFTER INSERT ON resources BEGIN
    INSERT INTO resources_fts (rowid, title, description, skill_tags)
    VALUES (new.rowid, new.title, COALESCE(new.description, ''), new.skill_tags);
END;

CREATE TRIGGER resources_fts_delete AFTER DELETE ON resources BEGIN
    INSERT INTO resources_fts (resources_fts, rowid, title, description, skill_tags)
    VALUES ('delete', old.rowid, old.title, COALESCE(old.description, ''), old.skill_tags);
END;

CREATE TRIGGER resources_fts_update AFTER UPDATE ON resources BEGIN
    INSERT INTO resources_fts (resources_fts, rowid, title, description, skill_tags)
    VALUES ('delete', old.rowid, old.title, COALESCE(old.description, ''), old.skill_tags);
    INSERT INTO resources_fts (rowid, title, description, skill_tags)
    VALUES (new.rowid, new.title, COALESCE(new.description, ''), new.skill_tags);
END;

CREATE VIRTUAL TABLE skills_fts USING fts5 (
    name,
    category,
    notes,
    content = 'skills',
    content_rowid = 'rowid',
    tokenize = 'porter unicode61'
);

CREATE TRIGGER skills_fts_insert AFTER INSERT ON skills BEGIN
    INSERT INTO skills_fts (rowid, name, category, notes)
    VALUES (new.rowid, new.name, new.category, COALESCE(new.notes, ''));
END;

CREATE TRIGGER skills_fts_delete AFTER DELETE ON skills BEGIN
    INSERT INTO skills_fts (skills_fts, rowid, name, category, notes)
    VALUES ('delete', old.rowid, old.name, old.category, COALESCE(old.notes, ''));
END;

CREATE TRIGGER skills_fts_update AFTER UPDATE ON skills BEGIN
    INSERT INTO skills_fts (skills_fts, rowid, name, category, notes)
    VALUES ('delete', old.rowid, old.name, old.category, COALESCE(old.notes, ''));
    INSERT INTO skills_fts (rowid, name, category, notes)
    VALUES (new.rowid, new.name, new.category, COALESCE(new.notes, ''));
END;

CREATE VIRTUAL TABLE applications_fts USING fts5 (
    company,
    role,
    notes,
    content = 'applications',
    content_rowid = 'rowid',
    tokenize = 'porter unicode61'
);

CREATE TRIGGER applications_fts_insert AFTER INSERT ON applications BEGIN
    INSERT INTO applications_fts (rowid, company, role, notes)
    VALUES (new.rowid, new.company, new.role, COALESCE(new.notes, ''));
END;

CREATE TRIGGER applications_fts_delete AFTER DELETE ON applications BEGIN
    INSERT INTO applications_fts (applications_fts, rowid, company, role, notes)
    VALUES ('delete', old.rowid, old.company, old.role, COALESCE(old.notes, ''));
END;

CREATE TRIGGER applications_fts_update AFTER UPDATE ON applications BEGIN
    INSERT INTO applications_fts (applications_fts, rowid, company, role, notes)
    VALUES ('delete', old.rowid, old.company, old.role, COALESCE(old.notes, ''));
    INSERT INTO applications_fts (rowid, company, role, notes)
    VALUES (new.rowid, new.company, new.role, COALESCE(new.notes, ''));
END;