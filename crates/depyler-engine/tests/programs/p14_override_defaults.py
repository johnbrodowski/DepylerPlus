class A:
    def f(self, k=2, tag="a"):
        return f"{tag}{k}"

    def go(self):
        return self.f()


class B(A):
    def f(self, k=10, tag="b"):
        return f"{tag}{k}"


class C(B):
    pass


def make():
    print("make")
    return C()


for x in [A(), B(), C()]:
    print(x.f(), x.f(5), x.f(tag="z"), x.go())
print(B().f(), make().f(1))
