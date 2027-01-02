def __getattr__(name: str):
    if name == "Revoked":
        # only when it is asked for
        from .late import Revoked

        return Revoked
    raise AttributeError(name)


def hook() -> str:
    return "hook"
