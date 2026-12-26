"""千枝开发扩展的同步 Python 客户端。仅使用标准库，一次连接一个 mm 进程。"""
import json
import subprocess
from contextlib import contextmanager
from queue import Empty, Queue
from threading import Thread


class RamoError(RuntimeError):
    """操作失败或状态未知。写入失败后需先重新核对导图。"""


def _receive(stream, queue):
    try:
        for line in stream:
            queue.put(line)
    finally:
        queue.put(None)


class Client:
    def __init__(self, process, timeout):
        self._process = process
        self._queue = Queue()
        self._timeout = timeout
        self._seq = 0
        self._reader = Thread(target=_receive, args=(process.stdout, self._queue), daemon=True)
        self._reader.start()

    def _call(self, method, params, notification=False):
        self._seq += 1
        request = {"jsonrpc": "2.0", "method": method, "params": params}
        if not notification:
            request["id"] = self._seq
        self._process.stdin.write(json.dumps(request, allow_nan=False) + "\n")
        self._process.stdin.flush()
        if notification:
            return None
        try:
            line = self._queue.get(timeout=self._timeout)
        except Empty as exc:
            self._process.kill()
            raise RamoError("命令超时，结果未知，不自动重试") from exc
        if not line:
            raise RamoError("Ramo 已停止响应")
        reply = json.loads(line)
        if reply.get("id") != self._seq:
            raise RamoError("返回的请求编号不匹配")
        if "error" in reply or reply.get("result", {}).get("isError"):
            raise RamoError(f"{method} 执行失败，请核对参数、当前文档和分支权限")
        return reply["result"]

    def run(self, command, **args):
        """执行单条注册命令，不自动打开、保存、重试或改变授权。"""
        report = self._call("tools/call", {
            "name": "mindmap_run",
            "arguments": {"commands": [{"id": command, "args": args}]},
        })
        return report["structuredContent"]["results"][0]["result"]

    def branch(self, topic, depth=2, notes=False):
        return self.run("assist.context", topic=topic, depth=depth, notes=notes)

    def propose(self, items, request=None):
        args = {"items": items}
        if request is not None:
            args["request"] = request
        return self.run("assist.propose", **args)

    def intent(self, topic, instruction):
        return self.run("assist.intent", topic=topic, instruction=instruction)

    def document(self, topic, text):
        return self.run("assist.document", topic=topic, text=text)

    def semantic(self, query, **options):
        return self.run("knowledge.semantic", query=query, **options)

    def recommend(self, topic, **options):
        return self.run("knowledge.recommend", topic=topic, **options)

    def answer(self, request, text, sources):
        return self.run("assist.answer", request=request, text=text, sources=sources)


@contextmanager
def connect(mm="mm", *, attach=False, name="ramo-python", timeout=60):
    """默认启动独立空白会话。仅在明确选择 attach 时连接用户窗口。"""
    process = subprocess.Popen([mm, "mcp"] + (["--attach"] if attach else []),
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                               encoding="utf-8")
    client = Client(process, timeout)
    try:
        client._call("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                                   "clientInfo": {"name": name, "version": "1"}})
        client._call("notifications/initialized", {}, notification=True)
        yield client
    finally:
        try:
            process.stdin.close()
        except BrokenPipeError:
            pass
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        client._reader.join(timeout=2)
        process.stdout.close()
    if process.returncode:
        raise RamoError("MCP 进程没有正常结束")
