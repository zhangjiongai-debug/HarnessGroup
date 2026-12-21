package store

import "context"

func (s *SQLiteStore) ProjectBoards(ctx context.Context, project string) (map[string][]byte, error) {
	query := "SELECT project_id,data FROM project_boards WHERE project_id=?"
	args := []any{project}
	if project == "" {
		query = "SELECT project_id,data FROM project_boards WHERE active=1"
		args = nil
	}
	rows, err := s.db.QueryContext(ctx, query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := map[string][]byte{}
	for rows.Next() {
		var id string
		var raw []byte
		if err := rows.Scan(&id, &raw); err != nil {
			return nil, err
		}
		out[id] = raw
	}
	return out, rows.Err()
}
func (s *SQLiteStore) SaveProjectBoard(ctx context.Context, id string, raw []byte, active bool) error {
	_, err := s.db.ExecContext(ctx, "INSERT OR REPLACE INTO project_boards VALUES(?,?,?)", id, raw, active)
	return err
}

func (s *SQLiteStore) TeamSession(ctx context.Context, sid string) (bool, error) {
	var found bool
	err := s.db.QueryRowContext(ctx, `SELECT EXISTS(SELECT 1 FROM project_boards b,json_each(b.data,'$.team') m WHERE json_extract(m.value,'$.session')=? AND json_extract(m.value,'$.stopped')=0)`, sid).Scan(&found)
	return found, err
}
