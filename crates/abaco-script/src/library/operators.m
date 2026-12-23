% SPDX-License-Identifier: MIT OR Apache-2.0
% The operators as functions, for `cellfun(@eq, ...)`, `bsxfun` and the like.

function c = and(a, b)
c = a & b;
end

function c = bsxfun(f, a, b)
% the operators expand their operands themselves
c = feval(f, a, b);
end

function c = eq(a, b)
c = a == b;
end

function c = ge(a, b)
c = a >= b;
end

function c = gt(a, b)
c = a > b;
end

function c = le(a, b)
c = a <= b;
end

function c = lt(a, b)
c = a < b;
end

function c = mldivide(a, b)
c = a \ b;
end

function c = mpower(a, b)
c = a ^ b;
end

function c = mrdivide(a, b)
c = a / b;
end

function c = ne(a, b)
c = a ~= b;
end

function c = not(a)
c = ~a;
end

function c = or(a, b)
c = a | b;
end

function c = reallog(a)
if any(a(:) < 0)
    error('Abaco:domain', '`reallog` needs non-negative values');
end
c = log(a);
end

function c = realpow(a, b)
c = a .^ b;
if ~isreal(c)
    error('Abaco:domain', '`realpow` would give a complex result');
end
end

function c = uminus(a)
c = -a;
end

function c = uplus(a)
c = a;
end
