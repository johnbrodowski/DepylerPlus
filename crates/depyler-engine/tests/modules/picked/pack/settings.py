import os

BASE = os.path.join("data", "x").replace("\\", "/")
JOBS_FILE = BASE + "/jobs.json"
USERS_FILE = BASE + "/users.json"
APP_DB = BASE + "/app.db"
LIMIT = 3
seen = 0


def touch():
    global seen
    seen += 1


def _unused():
    return not_there
