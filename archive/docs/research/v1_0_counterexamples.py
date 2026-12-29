"""复现 v1.0 附录的边界行为。使用 Python 3，仅读取指定版本的本地文档。"""
from hashlib import sha256
from pathlib import Path
from itertools import permutations
import re
p = Path(__file__).resolve().parents[1] / "星枢底座方案_v1.0.md"
if not __debug__:
    raise RuntimeError("请启用 Python 断言")
if sha256(p.read_bytes()).hexdigest() != "2432f32d74dcb421d22dc4d6adb6fc923e39ab3b5f1c9d6fbdcd98b81504c2b0":
    raise ValueError("v1.0 原稿已变化，请重新审阅附录后再运行")
code, = re.findall(r"~~~python\n(.*?)\n~~~", p.read_text("utf8"), re.S)
ns = {}
exec(code, ns)
h, r = ns["harvest_time"], ns["reference"]
for c in [[(180,3),(180,1)],[(180,1),(180,3)],[(60,0),(1500,2)],[(60,0)],[(0,0),(1440,2)]]:
    print(c,h(c),r(c))
pairs=[[(t,x),(t,y)] for t in range(1,480) for x,y in permutations(range(4),2)]
diff = sum(h(c) != r(c) for c in pairs)
print("同刻有序组合 / 不一致", len(pairs), diff)
assert (len(pairs), diff) == (5748, 2872)
assert (h([(180,3),(180,1)]), r([(180,3),(180,1)])) == (380,780)
assert h([(60,0),(1500,2)]) == 1920 and r([(60,0),(1500,2)]) is None
visible, fix = ns["visible"], ns["fix"]
events = [(190,300,"owner","identity"),(210,240,"owner","wilt")]
out = visible(events,"owner",300)
print("可见列表",out)
assert out == [(300,"identity"),(240,"wilt")]
assert len(visible(events+events,"owner",300)) == 4
f = dict(stock=0,broken=True,receipts=set())
first = fix(f,240,"same",True)
f["stock"] = 1
second = fix(f,245,"same",True)
print("同号失败后重投",first,second)
assert (first,second) == ("reject","fixed")
# Negative control: original tests should catch a disabled stale-event guard.
mutant=code.replace("version != generation","False")
assert mutant != code
try:
    exec(mutant,{})
except AssertionError:
    print("阴性对照：移除旧任务保护后，原断言确实报错")
else:
    raise AssertionError("原检查没有发现变异")
print("已复现 v1.0 样例的边界行为；这不是实现通过验收。")
