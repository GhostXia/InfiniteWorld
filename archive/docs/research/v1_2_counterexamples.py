"""复现文档附录的边界与独立情境，不访问任何游戏服务。"""
from pathlib import Path
from hashlib import sha256
import re

if not __debug__:
    raise RuntimeError("请启用断言")
p = Path(__file__).resolve().parents[1] / "星枢底座方案_v1.2.md"
raw = p.read_bytes()
if sha256(raw).hexdigest().upper() != "2D1AD52078825CCAC487E0E8F139E68BA073510E2C0690A9725463F6C3CA88C4":
    raise ValueError("原稿已变，请先核对版本")
codes = re.findall(r"~~~python\n(.*?)\n~~~", raw.decode("utf8").replace("\r\n", "\n"), re.S)
assert len(codes) == 2
ns = {}
for code in codes:
    exec(code, ns)
reserve, output, split = (ns[name] for name in ("reserve", "output", "split"))

def reset(initial):
    ns["used"] = dict.fromkeys("ABC", initial)
    ns["cap"] = dict.fromkeys("ABC", 100)
    ns["allocations"] = {}

# D01：正常对照，三地唯一预留，旧请求不重复扣费。
assert ns["used"] == dict(A=100, B=100, C=90)
assert not reserve("over-C", {"C": 11})
assert output("ABCC",1000) == output("ABC",1000) == 55
print("D01 正常对照", ns["used"])

# D02：附录只验证传入份额，不知道装的是哪一种设备。
reset(0)
assert reserve("tiny", {"A": 1})
assert output("ABC", 1000) == 55
print("D02 独立函数之间未绑定", ns["used"], output("ABC",1000))

# D03：仅改变核心上限，附录没有模拟降级后的停机/再授权。
reset(0)
assert reserve("x", ns["whole"])
ns["cap"]["B"]=25
assert reserve("x", ns["whole"]) and ns["used"]["B"] == 50
print("D03 原预留返回值", reserve("x", ns["whole"]), "当前上限", ns["cap"]["B"])

# D04：同一旧快照分开算两台有矿权的机器，不等于全矿裁决。
q = [output("ABC", 60) for _ in range(2)]
assert sum(q) == 110 and split(60, q) == [30, 30]
print("D04 两个候选", q, "共享尾矿按比例", split(60, q))

# D05：split 只能用于 total 不超过有效需求的争用。
assert split(65,[20,40]) == [22,43]
assert split(min(65,20+40),[20,40]) == [20,40]
print("D05 未截断的分配", split(65,[20,40]))

# D06：同一权益拆成两项，供需不变，三项余数互不相等。
assert split(65,[55,22]) == [46,19]
assert split(65,[8,47,22]) == [7,40,18]
print("D06 拆项前后", split(65,[55,22]), split(65,[8,47,22]))

# D07：同一矿量不同结算切片。
each = [sum(v) for v in zip(*(split(n,[5,3,2]) for n in (55,55,27)))]
assert each == [70,40,27] and split(137,[5,3,2]) == [69,41,27]
print("D07 分次/整体", each, split(137,[5,3,2]))

# D08：最大余数不保证每方累计值单调，不能直接做已发货差额。
assert split(4,[5,3,1]) == [2,1,1] and split(5,[5,3,1]) == [3,2,0]
print("D08 累计增产后的旧份额", split(4,[5,3,1]), split(5,[5,3,1]))

# D09：错误边界输入仅为本地函数适用范围检查。
assert output("ABC",100,power=-1) == -1
assert output("ABC",100,exit_limit=2.5) == 2.5
assert output("ABC",100,deep=True) == 55
try:
    split(0,[0,0])
except ZeroDivisionError:
    print("D09 零总权重未定义，负功率和小数上限未拦截")
else:
    raise AssertionError("检查原函数是否已更新")

# M01：条件模型，各区先占 10 点，接口已包含在内，忽略空间与能源瓶颈。
reset(10)
for i in range(6):
    assert reserve(str(i), {"A":15})
assert not reserve("more", {"A":15})
reset(10)
for i in range(18):
    assert reserve(str(i), {"A":5, "B" if i<9 else "C":10})
assert ns["used"] == dict(A=100,B=100,C=100)
assert sum(ns["used"].values()) - 30 == 18*15
print("M01 A 端本地/远程控制器", 6, 18, "净付费", 270)

# M02：固定 A 本地可用 90，邻区各 90；远端共享接口上限用承载点表示。
def controllers(neighbors, import_limit=None):
    remote = 90 * neighbors
    if import_limit is not None:
        remote = min(remote, import_limit)
    # x 台分摊，其他整机本地安装
    return max(x + (90 - 5*x)//15 for x in range(19) if 10*x <= remote)

assert [controllers(n) for n in (0,1,2,20)] == [6,12,18,18]
assert [controllers(n,60) for n in (0,1,2,20)] == [6,10,10,10]
print("M02 无/有 60 点接口上限", [(n,controllers(n),controllers(n,60)) for n in (0,1,2,20)])

# M03：共享区段的物理流量约束与 M02 的承载点是不同量纲。
needs = [40,40]
assert all(x<=50 for x in needs) and sum(needs)>50
assert split(50,needs) == [25,25]
print("M03 同一干线 50，分开请求与共享分配", needs, split(50,needs))

# M04：同一容量的新旧版本在同一生效时刻不可兼用。
def overlap(intervals, t):
    return sum(n for start,end,n in intervals if start <= t < end)
assert overlap([(0,10,60),(10,20,60)],10) == 60
assert overlap([(0,11,60),(10,20,60)],10) == 120
print("M04 100 点区：无重叠 60、重叠 120")
# P01：对照政策。由既有矿权决定分配单元，先合并该单元的有效需求。
def by_right(rows, ceiling):
    demands = {}
    for right, quantity in rows:
        demands[right] = demands.get(right, 0) + quantity
    weights = list(demands.values())
    if not sum(weights):
        return dict.fromkeys(demands, 0)
    return dict(zip(demands, split(min(sum(weights), ceiling), weights)))

for a in range(1,55):
    assert by_right([("X",a),("X",55-a),("Y",22)],65) == {"X":46,"Y":19}
assert by_right([("X",20),("Y",40)],65) == {"X":20,"Y":40}
assert by_right([],65) == {}
print("P01 同一矿权的 54 种二拆全部保持 46/19")

# P02：仅用于固定合同、固定权重、无中途换约的整数分货实验。
def pay(weights, batches):
    given = [0] * len(weights)
    history = []
    total = sum(weights)
    for batch in batches:
        for _ in range(batch):
            k = sum(given) + 1
            i = max(range(len(weights)), key=lambda j: k*weights[j]-given[j]*total)
            given[i] += 1
        history.append(tuple(given))
    return history

for weights in ([5,3,2],[5,3,1]):
    trace = pay(weights,[1]*137)
    assert all(all(a<=b for a,b in zip(u,v)) for u,v in zip(trace,trace[1:]))
    assert all(sum(v)==k for k,v in enumerate(trace,1))
    for cut in range(138):
        assert pay(weights,[cut,137-cut])[-1] == trace[-1]
    print("P02 固定权重持续交付", weights, pay(weights,[55,55,27]))
print("边界证据已复现。未连接服务器，非运行时漏洞或压测结论。")
