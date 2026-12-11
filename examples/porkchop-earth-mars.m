% Launch window to Mars in 2020: for each pair of departure and arrival dates, the heliocentric
% Lambert arc between Earth and Mars and the departure energy C3 it needs (km^2/s^2). The planets
% come from the analytic ephemeris (planetpos), good for choosing a window, not for flying one.
jd0 = juliandate(2020, 5, 1);
dep = jd0 + (0:2:160);                 % launch dates
arr = jd0 + 120 + (0:3:300);           % arrival dates
[vd, va] = porkchop('earth', 'mars', dep, arr);
c3 = (vd / 1e3).^2;                    % km^2/s^2

[best, k] = min(c3(:));
[ia, id] = ind2sub(size(c3), k);
fprintf('lowest C3 %.1f km^2/s^2: leave %.0f days after 1 May, fly %.0f days, arrive at %.1f km/s\n', ...
        best, dep(id) - jd0, arr(ia) - dep(id), va(ia, id) / 1e3);

figure(1);
z = min(c3, 40);                       % the colours stop at 40
z(isnan(c3)) = NaN;
imagesc(dep - jd0, arr - jd0, z);
title('Departure C3, Earth to Mars (km^2/s^2)');
xlabel('departure (days after 1 May 2020)'); ylabel('arrival (days after 1 May 2020)');
