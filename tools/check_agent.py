"""真实本地 MCP 会话冒烟测试。只操作新建的内存导图。"""
from pathlib import Path
import sys

from ramo_client import RamoError, connect


def check(mm):
    with connect(mm, name="ramo-check") as client:
        root = client.run("doc.outline")[0]["id"]
        child = client.run("topic.addChild", parent=root, title="阅读")["id"]
        client.run("insert.note", topic=child, text="隐藏备注")
        branch = client.branch(root)
        if "隐藏备注" in branch["text"] or branch["total"] != 2:
            raise RamoError("上下文范围错误")
        client.run("topic.setTitle", topic=child, title="阅读计划")
        delta = client.run("assist.changes", since=branch["cursor"])
        if [t["id"] for t in delta["topics"]] != [child]:
            raise RamoError("增量结果错误")
        preview = client.propose([{"kind": "add", "topic": child, "title": "下一步"}])
        if preview["client"] != "ramo-check":
            raise RamoError("没有记录 MCP 客户端")
        for cmd, args in [
            ("assist.apply", {"preview": preview["preview"], "indices": [0]}),
            ("assist.scope", {"topic": root}),
            ("assist.recipe", {}),
        ]:
            try:
                client.run(cmd, **args)
            except RamoError:
                continue
            raise RamoError(f"Agent 意外获得权限 {cmd}")
        if client.branch(root)["total"] != 2:
            raise RamoError("建议不应直接生效")
    print("MCP 分支读取、增量、建议和本地权限检查通过")


if __name__ == "__main__":
    check(Path(sys.argv[1]).resolve())
