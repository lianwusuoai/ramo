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
    with connect(mm, name="ramo-concepts") as client:
        root = client.run("doc.outline")[0]["id"]
        cost = client.run("topic.addChild", parent=root, title="控制成本")["id"]
        other = client.run("topic.addChild", parent=root, title="经费上限")["id"]
        if client.semantic("预算")["total"] != 2 or client.recommend(cost)["items"][0]["topic"] != other:
            raise RamoError("概念搜索或关联推荐错误")
        if len(client.intent(cost, "新增人力、设备")["items"]) != 2 or client.branch(cost)["total"] != 1:
            raise RamoError("自然语言增改应先审阅")
    with connect(mm, name="ramo-document") as client:
        root = client.run("doc.outline")[0]["id"]
        plan = client.document(root, "# 项目\n## 计划\n- 任务")
        if plan["items"][2]["parentIndex"] != 1 or client.branch(root)["total"] != 1:
            raise RamoError("文档建议层级或待审状态有误")
    print("MCP 分支、增量、建议、权限、自然语言、文档、语义搜索和关联检查通过")


if __name__ == "__main__":
    # 不能用 resolve()：安装包里的 mm 是链接，还原成主程序后就不是命令行工具了。
    check(Path(sys.argv[1]).absolute())
