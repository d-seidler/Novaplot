# R stats::lowess example using datasets::cars. From this directory:
# Rscript generate.R > cars.csv
cars <- datasets::cars
fit <- stats::lowess(cars, f = 2/3, iter = 3, delta = 0.01 * diff(range(cars$speed)))
stopifnot(all(fit$x == cars$speed))
writeLines("speed,dist,lowess")
writeLines(sprintf("%d,%d,%.6f", cars$speed, cars$dist, fit$y))
