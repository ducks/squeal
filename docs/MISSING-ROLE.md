# Missing roles

DDL reports undefined object (42704) for an unknown role. SET ROLE uses
invalid parameter value (22023). Both paths still validate the session
before resolving a name. The security_labels.py comparison matched 57
observations including both errors and restart.
