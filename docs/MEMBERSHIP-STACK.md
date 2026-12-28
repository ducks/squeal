# Keep IN expressions within the parser stack budget

Each level of nested IN previously reserved space for IS predicates and subqueries.
Separate those paths to keep the depth guard reachable on the standard debug test stack.
The existing membership_is_bounded_and_binds_all_elements test checks SQLSTATE 54000 on depth overflow, 128 list elements, empty lists and subquery binding.
