"""Compare observed plan counters, including pending multi-column entries."""
import json
from contextlib import closing
from pathlib import Path
import tempfile

from copy_cases import error_code, query
from search_path_reference import NamedClient, rows
from storage import Server
from transaction_timeout_reference import reference


def observe(port):
    with closing(NamedClient(port)) as client:
        def check(sql):
            events = query(client, sql)
            assert error_code(events) is None, (sql, events[:3])
            return rows(events)

        check("CREATE TABLE tags(id int, codes int[], labels text[])")
        check("CREATE INDEX tag_keys ON tags USING gin(codes, labels)")
        check("INSERT INTO tags VALUES (1,'{1}','{a}'),(2,'{}',NULL),(3,'{1,2}','{b,c}')")
        check("SET enable_seqscan=off")
        observations = []
        for term in ["codes @> '{}'", "codes @> '{1}' and labels && '{a,c}'",
                     "labels @> '{}'", "codes @> '{1}' and id=1", "codes @> '{4}'"]:
            sql = "EXPLAIN (ANALYZE, FORMAT json) SELECT * FROM tags WHERE " + term
            result = check(sql)
            plan = json.loads(result[0][0], parse_float=str)[0]["Plan"]
            child = plan["Plans"][0]
            observations.append(({k: plan[k] for k in [
                "Node Type", "Relation Name", "Alias", "Actual Rows",
                "Actual Loops", "Rows Removed by Index Recheck"]},
                {k: child[k] for k in [
                "Node Type", "Index Name", "Parent Relationship", "Actual Rows",
                "Actual Loops"]}, plan.get("Rows Removed by Filter")))
        return observations


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        pg = reference(root)
        try:
            expected = observe(pg.port)
        finally:
            pg.kill()
        server = Server(root / "db", root)
        try:
            actual = observe(server.port)
        finally:
            server.kill()
        for left, right in zip(expected, actual, strict=True):
            assert left == right, (left, right)
        print(len(actual), "JSON plan metrics matched PostgreSQL")
