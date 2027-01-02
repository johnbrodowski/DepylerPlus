import os


def here():
    return os.path.basename(os.path.dirname(os.path.abspath(__file__))) and os.path.basename(__file__)


PARENT = os.path.dirname(here())
